use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime, ScriptResourceLoader, WindowAnswer};

struct Pages;

impl ScriptResourceLoader for Pages {
    fn load(&self, _: &str) -> Option<String> {
        Some("<!doctype html><body>child".into())
    }
}

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, code: &str) {
    let value = rt.eval(code).unwrap();
    assert_eq!(rt.value_to_string(&value).unwrap(), "true", "{code}");
}

fn close_and_release<E: ScriptEngine>(url: &str, remote: bool) {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://parent.example.org/").unwrap();
    rt.parse_document_interleaved("<!doctype html><body>", &NoScriptLoader);
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval(&format!(
        r#"
        var child = open(), link = child.document.createElement('a');
        child.document.body.appendChild(link);
        link.href = '{url}';
        var refs = [new WeakRef(child), new WeakRef(child.Object), new WeakRef(link)];
        link.click();
    "#
    ))
    .unwrap();
    rt.run_event_loop(100).unwrap();
    assert_eq!(rt.remote_window_count(), usize::from(remote));
    check(
        &mut rt,
        "(() => { try { void child.document; } catch (e) { return e.name === 'SecurityError'; } return false; })()",
    );
    rt.collect_garbage();
    check(&mut rt, "child.close(); child.closed");
    rt.run_event_loop(100).unwrap();
    assert_eq!(rt.remote_window_count(), 0);
    rt.collect_garbage();
    check(
        &mut rt,
        "child.closed && refs[0].deref() === child && refs[2].deref() === link",
    );
    rt.eval("child = link = null").unwrap();
    rt.run_microtasks();
    for _ in 0..4 {
        rt.collect_garbage();
        rt.run_event_loop(16).unwrap();
    }
    check(&mut rt, "refs.every(ref => ref.deref() === undefined)");
}

#[cfg(target_pointer_width = "64")]
#[test]
fn vano_same_site() {
    close_and_release::<script_engine_nova::NovaEngine>("https://other.example.org/child", false);
}

#[cfg(target_pointer_width = "64")]
#[test]
fn vano_cross_site() {
    close_and_release::<script_engine_nova::NovaEngine>("https://other.test/child", true);
}

#[test]
fn bole_same_site() {
    close_and_release::<script_engine_boa::BoaEngine>("https://other.example.org/child", false);
}

#[test]
fn bole_cross_site() {
    close_and_release::<script_engine_boa::BoaEngine>("https://other.test/child", true);
}
