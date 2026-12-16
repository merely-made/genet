// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use script_engine_api::ScriptEngineLive;
use script_runtime_api::{NoScriptLoader, Runtime};

fn fixture<E: ScriptEngineLive>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://activation.test/page").unwrap();
    rt.parse_document_interleaved(
        r##"<body><form id=f>
        <label id=l for=c><span id=s>check</span></label>
        <input type=checkbox id=c><input type=radio name=g id=a checked>
        <input type=radio name=g id=b><button id=r type=reset>clear</button>
        <button id=go>send</button></form>
        <details id=d><summary id=t>open</summary><summary id=u>other</summary></details>
        <a href="#done" id=h>here</a></body>"##,
        &NoScriptLoader,
    );
    run(
        &mut rt,
        "var log=[]; for (var id of ['f','l','s','c','a','b','r','go','d','t','u','h']) window[id]=document.getElementById(id);",
    );
    rt
}

fn run<E: ScriptEngineLive>(rt: &mut Runtime<E>, source: &str) {
    if let Err(e) = rt.eval(source) {
        panic!("{}: {source}", rt.describe_error(&e));
    }
}

fn check<E: ScriptEngineLive>(rt: &mut Runtime<E>, expected: &str) {
    let result = rt.eval("log.join('|')").unwrap();
    assert_eq!(rt.value_to_string(&result).unwrap(), expected);
}

fn checks<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        c.indeterminate = true;
        f.addEventListener('click', e => {
          log.push(c.checked,c.indeterminate); e.preventDefault();
        }, {capture:true,once:true});
        c.click(); log.push(c.checked,c.indeterminate,l.control===c,l.form===f);
        var click;
        c.addEventListener('click', e=> { click=e; log.push(e.isTrusted); });
        c.addEventListener('input', e=>log.push(e.type,e.isTrusted,e.composed,click.currentTarget===null,click.eventPhase));
        c.addEventListener('change', e=>log.push(e.type,e.composed));
        s.click();
        c.dispatchEvent(new Event('click',{bubbles:true}));
        log.push(c.checked);
        r.addEventListener('click', e=>e.preventDefault(), {once:true});
        f.reset=()=>{throw Error('overridden')};
        let cancel=true;
        f.addEventListener('reset', e=>{log.push('reset'); if(cancel)e.preventDefault();cancel=false;});
        r.click();r.click();log.push(c.checked);r.click();log.push(c.checked);
    "#,
    );
    check(
        &mut rt,
        "true|false|false|true|true|true|false|input|true|true|true|0|change|false|false|true|reset|true|reset|false",
    );
}

fn labels<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        var labels=c.labels;
        log.push(labels instanceof NodeList, labels.length, labels.item(0)===l);
        c.type='hidden'; log.push(c.labels,labels.length,l.control,l.form===null);
        c.type='checkbox';log.push(labels===c.labels,labels[0]===l);
        var other=document.createElement('label');
        other.setAttribute('disabled','');
        other.appendChild(c); f.appendChild(other);
        log.push(labels.length,Array.from(labels)[1]===other);
        var hidden=document.createElement('input'); hidden.type='hidden';
        other.appendChild(hidden); hidden.click(); log.push(c.checked);
        c.disabled=true; other.click(); log.push(c.checked);
        l.remove(); log.push(labels.length,labels.item(0)===other);
    "#,
    );
    check(
        &mut rt,
        "true|1|true||0||true|true|true|2|true|true|true|1|true",
    );
}

fn radios<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        b.addEventListener('click',e=>{log.push(a.checked,b.checked);e.preventDefault()}, {once:true});
        b.addEventListener('change',()=>log.push('change'));
        b.click();log.push(a.checked,b.checked);
        b.click(); b.click();
        a.addEventListener('click',e=>{b.name='other';e.preventDefault()});
        a.click();log.push(a.checked,b.checked);
        c.remove();c.addEventListener('input',()=>log.push('detached'));c.click();log.push(c.checked);
    "#,
    );
    check(&mut rt, "false|true|true|false|change|false|false|true");
}

fn keyboard<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        c.addEventListener('click',e=>log.push('click',e.isTrusted));
        c.addEventListener('keydown',e=>Promise.resolve().then(()=>e.preventDefault()),{once:true});
        f.addEventListener('submit',e=>{e.preventDefault();log.push(e.submitter===go)});
        go.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter'}));
    "#,
    );
    let c = rt.eval("c.__ref").unwrap();
    let id = rt.engine_mut().reflector_data(&c).unwrap();
    rt.dispatch_form_focus(id, true).unwrap();
    for (down, repeat) in [
        (true, false),
        (false, false),
        (true, false),
        (true, true),
        (false, false),
    ] {
        rt.dispatch_host_key_step(id, " ", down, repeat, Default::default())
            .unwrap();
    }
    let go = rt.eval("go.__ref").unwrap();
    let go = rt.engine_mut().reflector_data(&go).unwrap();
    rt.dispatch_form_keydown(go, "Enter", Default::default())
        .unwrap();
    check(&mut rt, "click|true|true");
}

fn pointer<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        h.appendChild(l);
        h.addEventListener('click',()=>h.setAttribute('href','#changed'));
        c.onchange=()=>log.push('changed');
    "#,
    );
    let span = rt.eval("s.__ref").unwrap();
    let span = rt.engine_mut().reflector_data(&span).unwrap();
    let anchor = rt.eval("h.__ref").unwrap();
    let anchor = rt.engine_mut().reflector_data(&anchor).unwrap();
    assert_eq!(
        rt.dispatch_pointer_activation(span, None).unwrap(),
        (true, None)
    );
    assert_eq!(
        rt.dispatch_pointer_activation(anchor, None).unwrap(),
        (true, Some("#changed".to_owned()))
    );
    run(&mut rt, "h.onclick=()=>false");
    assert_eq!(
        rt.dispatch_pointer_activation(anchor, None).unwrap(),
        (false, None)
    );
    run(&mut rt, "log.push(location.hash==='')");
    check(&mut rt, "changed|true");
}

fn inline_cancel<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        h.setAttribute('onclick', 'log.push("attribute"); event.preventDefault()');
        var clone=h.cloneNode(); l.appendChild(clone);
        clone.addEventListener('click', e=>log.push(e.defaultPrevented));
        clone.click(); log.push(location.hash==='');
        clone.onclick=()=>false;
        clone.click(); log.push(location.hash==='');
        clone.removeAttribute('onclick');
        clone.click(); log.push(location.hash);
        c.checked=true;
        f.setAttribute('onreset','return false');
        r.click();log.push(c.checked);
        f.onreset=null; r.click(); log.push(c.checked);
    "#,
    );
    check(
        &mut rt,
        "attribute|true|true|true|true|false|#done|true|false",
    );
}

fn disclosure<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        d.addEventListener('toggle',e=>log.push(e.oldState,e.newState,e.bubbles));
        t.addEventListener('click',e=>e.preventDefault(),{once:true});
        t.click(); u.click(); log.push(d.open);
        t.click(); log.push(d.open);t.click(); log.push(d.open);
        h.addEventListener('click',e=>e.preventDefault(),{once:true});
        h.click();log.push(location.hash==='');h.click();
    "#,
    );
    rt.run_timers(8, 0.).unwrap();
    run(&mut rt, "log.push(location.hash)");
    check(&mut rt, "false|true|false|true|closed|closed|false|#done");
}

fn reports<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    run(
        &mut rt,
        r#"
        addEventListener('error',e=>{
          log.push(e.isTrusted ? e.message : 'untrusted');e.preventDefault();
          Promise.resolve().then(()=>log.push('between'));
        });
        addEventListener('error',()=>log.push('last'));
        EventTarget.prototype.dispatchEvent=()=>{throw Error('overridden')};
        setTimeout(()=>{Promise.resolve().then(()=>log.push('timer'));throw Error('timeout')},0);
        requestAnimationFrame(()=>{Promise.resolve().then(()=>log.push('frame'));throw Error('raf')});
    "#,
    );
    rt.run_timers(4, 0.).unwrap();
    rt.run_animation_frame_callbacks(10.).unwrap();
    rt.report_script_exception("source", None);
    check(
        &mut rt,
        "timer|timeout|between|last|frame|raf|between|last|source|between|last",
    );
}

macro_rules! cases {
    ($engine:ty) => {
        #[test]
        fn preactivation_and_label_reset() {
            checks::<$engine>();
        }
        #[test]
        fn label_forwarding_and_live_list() {
            labels::<$engine>();
        }
        #[test]
        fn radio_rollback_and_detachment() {
            radios::<$engine>();
        }
        #[test]
        fn key_cancellation_and_activation() {
            keyboard::<$engine>();
        }
        #[test]
        fn summary_and_anchor() {
            disclosure::<$engine>();
        }
        #[test]
        fn inline_and_idl_cancellation() {
            inline_cancel::<$engine>();
        }
        #[test]
        fn host_follows_only_the_selected_link() {
            pointer::<$engine>();
        }
        #[test]
        fn timer_frame_and_error_order() {
            reports::<$engine>();
        }
    };
}
mod bole {
    use super::*;
    cases!(script_engine_boa::BoaEngine);
}
#[cfg(not(target_arch = "wasm32"))]
mod vano {
    use super::*;
    cases!(script_engine_nova::NovaEngine);
}
