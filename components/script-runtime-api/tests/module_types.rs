use script_engine_api::ScriptEngine;

#[path = "support/network.rs"]
#[allow(dead_code)]
mod network;

use network::{File, Network, log, run};

const ATTEMPT: &str = "<script>
  function attempt(specifier, type) {
    return import(specifier, type && { with: { type: type } }).then(
      function(ns) { log.push(JSON.stringify(ns.default)); return ns; },
      function(e) { log.push(e.constructor.name); return e; });
  }
</script>";

fn a_json_file_is_a_module_with_its_value<E: ScriptEngine>() {
    let net = Network::new(&[(
        "a.js",
        "import data from './data.json' with { type: 'json' };
         data.seen = true;
         export { data };",
    )]);
    net.serve(
        "data.json",
        File::new("application/json; charset=utf-8", "\u{feff}{\"n\": [1, 2]}"),
    );
    net.serve("geo.json", File::new("application/geo+json", "null"));
    let mut rt = net.open::<E>(ATTEMPT);
    assert_eq!(
        run(
            &mut rt,
            "import('./a.js').then(async function(a) {
               log.push(JSON.stringify(a.data));
               var ns = await attempt('./data.json', 'json');
               log.push(ns.default === a.data, Object.keys(ns));
             });",
        ),
        "{\"n\":[1,2],\"seen\":true} | {\"n\":[1,2],\"seen\":true} | true | default"
    );
    assert_eq!(run(&mut rt, "attempt('./geo.json', 'json');"), "null");
    assert_eq!(net.requested(), ["a.js", "data.json", "geo.json"]);
}

fn a_text_file_is_a_module_whatever_its_type<E: ScriptEngine>() {
    let net = Network::new(&[]);
    net.serve("page.html", File::new("text/html", "\u{feff}<p>\u{e9}"));
    net.serve("data.json", File::new("application/json", "{\"n\": 1}"));
    let mut rt = net.open::<E>(ATTEMPT);
    assert_eq!(
        run(&mut rt, "attempt('./page.html', 'text');"),
        "\"<p>\u{e9}\""
    );
    assert_eq!(
        run(
            &mut rt,
            "attempt('./data.json', 'text').then(function() { return attempt('./data.json', 'json'); });",
        ),
        "\"{\\\"n\\\": 1}\" | {\"n\":1}"
    );
    assert_eq!(net.requested(), ["page.html", "data.json", "data.json"]);
}

fn files_that_do_not_fit_their_type_are_refused<E: ScriptEngine>() {
    let net = Network::new(&[("a.js", "export default 1;")]);
    net.serve("bad.json", File::new("application/json", "{"));
    net.serve(
        "parent.js",
        File::script("import './bad.json' with { type: 'json' };"),
    );
    net.serve("data.json", File::new("application/json", "1"));
    net.serve("style.css", File::new("text/css", "p {}"));
    let mut rt = net.open::<E>(ATTEMPT);
    for (call, answer) in [
        ("attempt('./bad.json', 'json')", "SyntaxError"),
        ("attempt('./parent.js')", "SyntaxError"),
        ("attempt('./a.js', 'json')", "TypeError"),
        ("attempt('./data.json')", "TypeError"),
        ("attempt('./style.css')", "TypeError"),
        ("attempt('./a.js', 'nonsense')", "TypeError"),
        ("attempt('./a.js', 'javascript-or-wasm')", "TypeError"),
        ("attempt('./a.js')", "1"),
    ] {
        assert_eq!(run(&mut rt, &format!("{call};")), answer, "{call}");
    }
    assert_eq!(
        run(
            &mut rt,
            "Promise.all([attempt('./bad.json', 'json'), attempt('./parent.js')])
               .then(function(errors) { log.push(errors[0] === errors[1]); });",
        ),
        "SyntaxError | SyntaxError | true"
    );
    assert_eq!(log(&mut rt), "");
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
    a_json_file_is_a_module_with_its_value,
    a_text_file_is_a_module_whatever_its_type,
    files_that_do_not_fit_their_type_are_refused,
);
