use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime, WindowAnswer};

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, code: &str) {
    let v = rt.eval(code).unwrap();
    assert_eq!(rt.value_to_string(&v).unwrap(), "true", "{code}");
}

fn each_window_has_its_focus<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://parent.example.org/").unwrap();
    rt.parse_document_interleaved("<!doctype html><input id=a><input id=b>", &NoScriptLoader);
    rt.set_window_policy(|_| WindowAnswer::Open);
    check(
        &mut rt,
        r#"
        var log = [], a = document.getElementById('a');
        a.focus();
        var w = open('', 'child'), d = w.document;
        d.body.innerHTML = '<input id=c><input id=d>';
        var c = d.getElementById('c'), e = d.getElementById('d');
        for (const [name, target] of [['top', window], ['child', w], ['a', a], ['c', c], ['d', e]])
            for (const type of ['focus', 'blur'])
                target.addEventListener(type, () => log.push(name + ' ' + type));
        c.focus();
        document.activeElement === a && d.activeElement === c && document.hasFocus() && d.hasFocus()
    "#,
    );
    check(&mut rt, "log.join() === 'c focus'");
    check(
        &mut rt,
        "log = []; e.focus(); d.activeElement === e && log.join() === 'c blur,d focus'",
    );
    rt.set_window_focus(false).unwrap();
    check(
        &mut rt,
        "!document.hasFocus() && d.hasFocus() && a.matches(':focus') === false && e.matches(':focus')",
    );
    check(&mut rt, "log.slice(2).join() === 'a blur,top blur'");
    check(
        &mut rt,
        "log = []; e.blur(); d.activeElement === d.body && log.join() === 'd blur'",
    );
    rt.set_window_focus(true).unwrap();
    check(&mut rt, "document.activeElement === a && a.matches(':focus')");
}

#[test]
fn each_window_has_its_focus_bole() {
    each_window_has_its_focus::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn each_window_has_its_focus_vano() {
    each_window_has_its_focus::<script_engine_nova::NovaEngine>();
}
