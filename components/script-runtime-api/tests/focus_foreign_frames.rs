use script_engine_api::ScriptEngineLive;
use script_runtime_api::{FormKeyModifiers, NoScriptLoader, Runtime};

fn eval<E: ScriptEngineLive>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt
        .eval(source)
        .unwrap_or_else(|e| panic!("{}: {source}", rt.describe_error(&e)));
    rt.value_to_string(&value).unwrap()
}

fn said<E: ScriptEngineLive>(rt: &mut Runtime<E>) -> String {
    rt.run_event_loop(100).unwrap();
    eval(rt, "log.splice(0).join()")
}

fn tab<E: ScriptEngineLive>(rt: &mut Runtime<E>, shift: bool) -> String {
    let modifiers = FormKeyModifiers {
        shift,
        ..Default::default()
    };
    rt.dispatch_focused_key("Tab", true, false, modifiers)
        .unwrap();
    said(rt)
}

fn fixture<E: ScriptEngineLive>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://parent.test/").unwrap();
    rt.parse_document_interleaved(
        "<!doctype html><input id=a><div id=place></div><input id=b>",
        &NoScriptLoader,
    );
    eval(
        &mut rt,
        r#"
        var log = [], frame = document.createElement('iframe');
        frame.id = 'frame';
        frame.sandbox = 'allow-scripts';
        frame.srcdoc = `<!doctype html><input id=c><script>
            var c = document.getElementById('c'), tell = text => parent.postMessage(text, '*');
            for (const type of ['focus', 'blur']) {
                addEventListener(type, () => tell('inner ' + type));
                c.addEventListener(type, () => tell('c ' + type));
            }
            onmessage = e => tell(String(eval(e.data)));
        <\/script>`;
        place.append(frame);
        onmessage = e => log.push(e.data);
        for (const type of ['focus', 'blur'])
            for (const [name, target] of [['top', window], ['a', a], ['b', b], ['frame', frame]])
                target.addEventListener(type, () => log.push(name + ' ' + type));
        var at = () => document.activeElement.id + ' ' + document.hasFocus();
        var ask = text => frame.contentWindow.postMessage(text, '*');
    "#,
    );
    rt.run_event_loop(100).unwrap();
    eval(&mut rt, "log = []");
    rt
}

fn script_moves_focus_in_and_out<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    eval(&mut rt, "a.focus(); frame.focus()");
    assert_eq!(
        said(&mut rt),
        "a focus,a blur,top blur,frame focus,inner focus"
    );
    assert_eq!(eval(&mut rt, "at()"), "frame true");
    eval(&mut rt, "ask('document.hasFocus()')");
    assert_eq!(said(&mut rt), "true");
    eval(&mut rt, "b.focus()");
    assert_eq!(said(&mut rt), "top focus,frame blur,b focus,inner blur");
    assert_eq!(eval(&mut rt, "at()"), "b true");
    eval(&mut rt, "ask('document.hasFocus()')");
    assert_eq!(said(&mut rt), "false");
    eval(&mut rt, "frame.focus(); ask('c.focus()')");
    assert_eq!(
        said(&mut rt),
        "b blur,top blur,frame focus,inner focus,c focus,undefined"
    );
    assert_eq!(eval(&mut rt, "at()"), "frame true");
    eval(&mut rt, "frame.blur()");
    assert_eq!(said(&mut rt), "top focus,frame blur,c blur,inner blur");
    assert_eq!(eval(&mut rt, "at()"), " true");
}

fn tab_walks_through<E: ScriptEngineLive>() {
    let mut rt = fixture::<E>();
    assert_eq!(tab(&mut rt, false), "a focus");
    assert_eq!(tab(&mut rt, false), "a blur,top blur,inner focus,c focus");
    assert_eq!(eval(&mut rt, "at()"), "frame true");
    assert_eq!(tab(&mut rt, false), "top focus,b focus,c blur,inner blur");
    assert_eq!(eval(&mut rt, "at()"), "b true");
    assert_eq!(tab(&mut rt, true), "b blur,top blur,inner focus,c focus");
    assert_eq!(tab(&mut rt, true), "top focus,a focus,c blur,inner blur");
}

macro_rules! on_engine {
    ($name:ident, $engine:ty) => {
        mod $name {
            use super::*;
            #[test]
            fn script_moves_focus() {
                script_moves_focus_in_and_out::<$engine>();
            }
            #[test]
            fn tab_moves_focus() {
                tab_walks_through::<$engine>();
            }
        }
    };
}

on_engine!(bole, script_engine_boa::BoaEngine);
#[cfg(target_pointer_width = "64")]
on_engine!(vano, script_engine_nova::NovaEngine);
