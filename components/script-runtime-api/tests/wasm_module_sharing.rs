use std::time::{Duration, Instant};

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime, ScriptResourceLoader, WorkerPolicy};

const ANSWER: &str = r#"(module (func (export "answer") (result i32) (i32.const 42)))"#;

const LENGTH: &str = r#"(module
  (import "wasm:js-string" "length" (func $length (param externref) (result i32)))
  (import "strings" "four" (global $text externref))
  (func (export "answer") (result i32) (call $length (global.get $text))))"#;

const PAGE: &str = "
  var log = [];
  function answer(module) {
    return module instanceof WebAssembly.Module && new WebAssembly.Instance(module, {}).exports.answer();
  }
  function attempt(run) {
    try { run(); return 'accepted'; } catch (error) { return error.name; }
  }";

const FRAME: &str = "<script>
  function tell(event, text) {
    parent.postMessage([event.type, event.origin, text].map(String).join(' '), '*');
  }
  addEventListener('message', function(event) {
    tell(event, new WebAssembly.Instance(event.data).exports.answer());
  });
  addEventListener('messageerror', function(event) { tell(event, event.data); });
</script>";

const WORKER: &str = "
  function answer(module) { return new WebAssembly.Instance(module, {}).exports.answer(); }
  onmessage = function(event) {
    var data = event.data, port = data.port;
    if (port === undefined) {
      postMessage([answer(data.module), data.module === data.again, data.module]);
      return;
    }
    port.onmessage = function(event) {
      port.postMessage([answer(event.data), event.data]);
    };
  };";

struct Site;

impl ScriptResourceLoader for Site {
    fn load(&self, url: &str) -> Option<String> {
        Some(if url.ends_with(".js") { WORKER } else { FRAME }.to_owned())
    }
}

fn page<E: ScriptEngine>(module: &str, options: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://app.page.test/")
        .expect("document URL");
    rt.set_script_resource_loader(Box::new(Site));
    rt.set_worker_policy(WorkerPolicy::TrustedCooperative {
        resource_timeout: Duration::from_secs(30),
        shutdown_grace: Duration::from_millis(500),
    });
    rt.parse_document_interleaved("<body></body>", &NoScriptLoader);
    rt.eval(PAGE).expect("page script");
    let bytes = wat::parse_str(module).expect("wat");
    rt.eval(&format!(
        "var module = new WebAssembly.Module(new Uint8Array({bytes:?}), {options});"
    ))
    .expect("module");
    rt
}

fn log<E: ScriptEngine>(rt: &mut Runtime<E>) -> String {
    let value = rt.eval("log.splice(0).join(' | ')").expect("log");
    rt.value_to_string(&value).expect("text")
}

fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    rt.eval(source).expect(source);
    rt.run_event_loop(200).expect("tasks");
    log(rt)
}

fn run_with_workers<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    rt.eval(source).expect(source);
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        rt.pump_workers();
        rt.run_event_loop(50).expect("tasks");
        let seen = log(rt);
        if !seen.is_empty() {
            return seen;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    String::new()
}

fn a_copy_is_a_new_module<E: ScriptEngine>() {
    let mut rt = page::<E>(ANSWER, "undefined");
    assert_eq!(
        run(
            &mut rt,
            "module.note = 1;
             var copies = structuredClone({ one: module, list: [module] });
             log.push(copies.one === copies.list[0], copies.one === module, 'note' in copies.one);
             log.push(Object.getPrototypeOf(copies.one) === WebAssembly.Module.prototype);
             log.push(WebAssembly.Module.exports(copies.one)[0].name, answer(copies.one));
             log.push(attempt(function() { structuredClone(module, { transfer: [module] }); }));",
        ),
        "true | false | false | true | answer | 42 | DataCloneError"
    );
}

fn a_copy_keeps_its_builtins<E: ScriptEngine>() {
    let options = "{ builtins: ['js-string'], importedStringConstants: 'strings' }";
    let mut rt = page::<E>(LENGTH, options);
    assert_eq!(
        run(
            &mut rt,
            "var copy = structuredClone(module), second = structuredClone(copy);
             log.push(WebAssembly.Module.imports(copy).length, answer(copy), answer(second));",
        ),
        "0 | 4 | 4"
    );
    assert_eq!(
        run_with_workers(
            &mut rt,
            "var worker = new Worker('worker.js');
             worker.onmessage = function(event) { log.push(event.data[0], answer(event.data[2])); };
             worker.postMessage({ module: module });",
        ),
        "4 | 4"
    );
}

fn stored_values_cannot_hold_a_module<E: ScriptEngine>() {
    let mut rt = page::<E>(ANSWER, "undefined");
    assert_eq!(
        run(
            &mut rt,
            "history.replaceState('before', '');
             log.push(attempt(function() { history.pushState(module, ''); }), history.state);
             var opened = indexedDB.open('modules');
             opened.onupgradeneeded = function() { opened.result.createObjectStore('store'); };
             opened.onsuccess = function() {
               var store = opened.result.transaction('store', 'readwrite').objectStore('store');
               log.push(attempt(function() { store.put({ inside: module }, 1); }));
               log.push(attempt(function() { store.put({ inside: 1 }, 1); }));
             };",
        ),
        "DataCloneError | before | DataCloneError | accepted"
    );
    assert_eq!(
        run(
            &mut rt,
            "var inner, copy = structuredClone({
               get first() { inner = attempt(function() { history.pushState(module, ''); }); },
               second: module,
             });
             log.push(inner, answer(copy.second));
             log.push(attempt(function() {
               history.pushState({
                 get first() { inner = answer(structuredClone(module)); },
                 second: module,
               }, '');
             }), inner);",
        ),
        "DataCloneError | 42 | DataCloneError | 42"
    );
}

fn frames_on_the_same_site_get_a_module<E: ScriptEngine>() {
    let mut rt = page::<E>(ANSWER, "undefined");
    rt.eval(&format!(
        "var content = {FRAME:?};
         addEventListener('message', function(event) {{ log.push(event.data); }});
         function send(attributes) {{
           var frame = document.createElement('iframe');
           for (var name in attributes) frame.setAttribute(name, attributes[name]);
           frame.onload = function() {{ frame.contentWindow.postMessage(module, '*'); }};
           document.body.append(frame);
         }}"
    ))
    .expect("frame script");
    let received = "message https://app.page.test 42";
    let refused = "messageerror https://app.page.test null";
    for (frame, expected) in [
        ("{ src: 'https://app.page.test/frame' }", received),
        ("{ src: 'https://other.page.test:8443/frame' }", received),
        ("{ srcdoc: content }", received),
        ("{ src: 'https://other.test/frame' }", refused),
        (
            "{ src: 'data:text/html,' + encodeURIComponent(content) }",
            refused,
        ),
        ("{ srcdoc: content, sandbox: 'allow-scripts' }", refused),
    ] {
        assert_eq!(
            run(&mut rt, &format!("send({frame});")),
            expected,
            "{frame}"
        );
    }
}

fn workers_share_modules_with_their_page<E: ScriptEngine>() {
    let mut rt = page::<E>(ANSWER, "undefined");
    assert_eq!(
        run_with_workers(
            &mut rt,
            "var worker = new Worker('worker.js');
             worker.onmessage = function(event) {
               var back = event.data[2];
               log.push(event.data[0], event.data[1], answer(back), back === module);
             };
             worker.postMessage({ module: module, again: module });",
        ),
        "42 | true | 42 | false"
    );
    assert_eq!(
        run_with_workers(
            &mut rt,
            "var channel = new MessageChannel();
             channel.port1.onmessage = function(event) {
               log.push(event.data[0], answer(event.data[1]));
             };
             worker.postMessage({ port: channel.port2 }, [channel.port2]);
             channel.port1.postMessage(module);",
        ),
        "42 | 42"
    );
}

macro_rules! both {
    ($($case:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $case() { super::$case::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $case() { super::$case::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both!(
    a_copy_is_a_new_module,
    a_copy_keeps_its_builtins,
    stored_values_cannot_hold_a_module,
    frames_on_the_same_site_get_a_module,
    workers_share_modules_with_their_page,
);
