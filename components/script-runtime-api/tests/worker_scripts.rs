use script_engine_api::ScriptEngine;

#[path = "support/network.rs"]
#[allow(dead_code)]
mod network;
#[path = "support/workers.rs"]
#[allow(dead_code)]
mod workers;

use network::{File, Network, log, read};
use workers::{answers, details, page, quiet};

const BOTH_KINDS: [&str; 2] = ["{}", "{ type: 'module' }"];

const GRAPH: [(&str, &str); 2] = [
    ("lib/a.js", "import './b.js'; export const name = 'a' + b;"),
    ("lib/b.js", "globalThis.b = 'b';"),
];

fn module_workers_load_their_graph<E: ScriptEngine>() {
    let net = Network::new(&GRAPH);
    net.serve("data.json", File::new("application/json", "{\"n\": 7}"));
    net.serve(
        "w.js",
        File::script(
            "import { name } from './lib/a.js';
             import data from './data.json' with { type: 'json' };
             postMessage([name, data.n, import.meta.url, self.name, this].join(' '));
             try { importScripts('lib/b.js'); } catch (e) { postMessage(e.name); }",
        ),
    );
    let mut rt = page::<E>(&net);
    rt.eval("start('w.js', { type: 'module', name: 'me' });")
        .expect("start");
    assert_eq!(
        answers(&mut rt, 2),
        "ab 7 https://page.test/dir/w.js me  | TypeError"
    );
    for (url, expected) in [
        (
            "w.js",
            "same-origin same-origin worker https://page.test/dir/index.html https://page.test",
        ),
        (
            "lib/a.js",
            "cors same-origin worker https://page.test/dir/w.js https://page.test",
        ),
        (
            "lib/b.js",
            "cors same-origin worker https://page.test/dir/lib/a.js https://page.test",
        ),
        (
            "data.json",
            "cors same-origin json https://page.test/dir/w.js https://page.test",
        ),
    ] {
        assert_eq!(details(&net, url), expected, "{url}");
    }
}

fn workers_import_on_demand<E: ScriptEngine>() {
    for options in BOTH_KINDS {
        let net = Network::new(&GRAPH);
        net.serve(
            "w.js",
            File::script(
                "import('./lib/a.js')
                   .then(function(ns) { postMessage(ns.name); return import('./gone.js'); })
                   .catch(function(e) { postMessage(e.name); });",
            ),
        );
        let mut rt = page::<E>(&net);
        rt.eval(&format!("start('w.js', {options});"))
            .expect("start");
        assert_eq!(answers(&mut rt, 2), "ab | TypeError", "{options}");
        assert_eq!(
            details(&net, "lib/a.js"),
            "cors same-origin script https://page.test/dir/w.js https://page.test",
            "{options}"
        );
    }
}

fn workers_load_webassembly<E: ScriptEngine>() {
    let wasm = |text: &str| File::new("application/wasm", wat::parse_str(text).expect("wat"));
    let net = Network::new(&[
        (
            "w.js",
            "import { answer } from './answer.wasm';
             import source module from './answer.wasm';
             postMessage([answer(), module instanceof WebAssembly.Module].join());",
        ),
        (
            "tell.js",
            "export function tell(n) { postMessage('told ' + n); }",
        ),
    ]);
    net.serve(
        "answer.wasm",
        wasm(r#"(module (func (export "answer") (result i32) (i32.const 42)))"#),
    );
    net.serve(
        "root.wasm",
        wasm(
            r#"(module
                 (import "./tell.js" "tell" (func $tell (param i32)))
                 (func $start (call $tell (i32.const 7)))
                 (start $start))"#,
        ),
    );
    let mut rt = page::<E>(&net);
    for (url, expected) in [("w.js", "42,true"), ("root.wasm", "told 7")] {
        rt.eval(&format!("start('{url}', {{ type: 'module' }});"))
            .expect("start");
        assert_eq!(answers(&mut rt, 1), expected, "{url}");
    }
}

fn a_worker_without_its_script_gets_a_plain_event<E: ScriptEngine>() {
    let run = "postMessage('ran');";
    let refused = [
        ("missing", None),
        ("status", Some(File::script(run).status(404))),
        ("type", Some(File::script(run).mime("text/plain"))),
        (
            "syntax",
            Some(File::script("postMessage('ran'); const broken = ;")),
        ),
    ];
    let mut cases: Vec<_> = BOTH_KINDS
        .into_iter()
        .flat_map(|options| {
            let refused = refused.clone().into_iter();
            refused.map(move |(name, file)| (name, file, options))
        })
        .collect();
    for (name, text) in [
        ("dependency", "import './gone.js'; postMessage('ran');"),
        (
            "export",
            "import { gone } from './a.js'; postMessage('ran');",
        ),
        (
            "broken dependency",
            "import './broken.js'; postMessage('ran');",
        ),
    ] {
        cases.push((name, Some(File::script(text)), BOTH_KINDS[1]));
    }
    for (name, file, options) in cases {
        let net = Network::new(&[("a.js", ""), ("broken.js", "const broken = ;")]);
        if let Some(file) = file {
            net.serve("w.js", file);
        }
        let mut rt = page::<E>(&net);
        rt.eval(&format!("start('w.js', {options}).postMessage(1);"))
            .expect("start");
        assert_eq!(answers(&mut rt, 1), "failed", "{name} {options}");
        assert_eq!(quiet(&mut rt), "", "{name} {options}");
        let console = rt.host().borrow().console.join("\n");
        assert!(console.contains("dir/w.js"), "{name} {options}: {console}");
    }
}

fn errors_in_a_running_worker_do_not_stop_it<E: ScriptEngine>() {
    for options in BOTH_KINDS {
        let net = Network::new(&[(
            "w.js",
            "onmessage = function(event) { postMessage('got ' + event.data); };
             postMessage('before');
             throw new Error('boom');",
        )]);
        let mut rt = page::<E>(&net);
        rt.eval(&format!("start('w.js', {options}).postMessage('early');"))
            .expect("start");
        assert_eq!(
            answers(&mut rt, 3),
            "before | uncaught Error: boom | got early",
            "{options}"
        );
    }
}

fn options_are_read_in_order<E: ScriptEngine>() {
    let mut rt = page::<E>(&Network::new(&[]));
    assert_eq!(
        read(
            &mut rt,
            "var seen = [];
             var address = { toString: function() { seen.push('address'); return 'w.js'; } };
             new Worker(address, {
               get type() { seen.push('type'); return 'classic'; },
               get name() { seen.push('name'); },
               get credentials() { seen.push('credentials'); return 'omit'; },
             }).terminate();
             seen.join()",
        ),
        "address,credentials,name,type"
    );
    for (given, outcome) in [
        ("", "TypeError"),
        ("'w.js', 1", "TypeError"),
        ("'w.js', { type: 'script' }", "TypeError"),
        ("'w.js', { credentials: 'all' }", "TypeError"),
        ("'https://[', { type: 'script' }", "TypeError"),
        ("'https://['", "SyntaxError DOMException"),
        ("'w.js', null", "started"),
        (
            "'w.js', { type: undefined, credentials: undefined }",
            "started",
        ),
    ] {
        let source = format!(
            "(function() {{
               try {{ new Worker({given}).terminate(); return 'started'; }}
               catch (e) {{ return e.name + (e instanceof DOMException ? ' DOMException' : ''); }}
             }})()"
        );
        assert_eq!(read(&mut rt, &source), outcome, "{given}");
    }
}

fn only_module_workers_choose_their_credentials<E: ScriptEngine>() {
    for (options, root, dependency) in [
        ("{ type: 'module', credentials: 'omit' }", "omit", "omit"),
        (
            "{ type: 'module', credentials: 'include' }",
            "include",
            "include",
        ),
        ("{ credentials: 'include' }", "same-origin", "same-origin"),
    ] {
        let net = Network::new(&GRAPH);
        let import = match options.contains("module") {
            true => "import './lib/b.js';",
            false => "importScripts('lib/b.js');",
        };
        net.serve("w.js", File::script(&format!("{import} postMessage(b);")));
        let mut rt = page::<E>(&net);
        rt.eval(&format!("start('w.js', {options});"))
            .expect("start");
        assert_eq!(answers(&mut rt, 1), "b", "{options}");
        assert_eq!(net.request("w.js").credentials, root, "{options}");
        assert_eq!(net.request("lib/b.js").credentials, dependency, "{options}");
    }
}

fn a_redirected_worker_lives_at_its_new_address<E: ScriptEngine>() {
    let net = Network::new(&[("/other/near.js", "postMessage('near');")]);
    let real = "https://page.test/other/real.js";
    net.serve(
        "classic.js",
        File::script("postMessage(location.href); importScripts('near.js');").redirected_to(real),
    );
    net.serve(
        "module.js",
        File::script(
            "import './near.js'; postMessage([location.href, import.meta.url].join(' '));",
        )
        .redirected_to(real),
    );
    let mut rt = page::<E>(&net);
    rt.eval("start('classic.js#part');").expect("start");
    assert_eq!(
        answers(&mut rt, 2),
        "https://page.test/other/real.js#part | near"
    );
    rt.eval("start('module.js', { type: 'module' });")
        .expect("start");
    assert_eq!(answers(&mut rt, 2), format!("near | {real} {real}"));
}

fn imported_scripts_are_checked_like_the_standard_says<E: ScriptEngine>() {
    let net = Network::new(&[
        (
            "w.js",
            "function attempt() {
               try { importScripts.apply(null, arguments); return 'ran'; }
               catch (e) { return e instanceof DOMException ? e.name : 'thrown ' + e; }
             }
             onmessage = function(event) { postMessage(attempt.apply(null, event.data)); };",
        ),
        ("lib/a.js", "importScripts('b.js'); import('./c.js');"),
        ("b.js", "postMessage('dir/b');"),
        ("lib/b.js", "postMessage('lib/b');"),
        ("c.js", "postMessage('dir/c');"),
        ("lib/c.js", "postMessage('lib/c');"),
        ("throws.js", "throw 5;"),
    ]);
    net.serve("refused.js", File::script("postMessage(1);").status(404));
    net.serve("plain.js", File::new("text/plain", "postMessage(1);"));
    for (name, text) in [
        ("fine", "postMessage('fine');"),
        ("throws", "throw new Error('secret');"),
        ("broken", "const broken = ;"),
    ] {
        let url = format!("https://other.test/{name}.js");
        net.serve(&url, File::script(text).kind("opaque"));
    }
    let mut rt = page::<E>(&net);
    rt.eval("var worker = start('w.js');").expect("start");
    for (given, expected) in [
        ("", "ran"),
        ("'lib/a.js'", "dir/b | ran | lib/c"),
        ("'throws.js', 'never.js'", "thrown 5"),
        ("'never.js', 'https://['", "SyntaxError"),
        ("'gone.js'", "NetworkError"),
        ("'refused.js'", "NetworkError"),
        ("'plain.js'", "NetworkError"),
        ("'https://other.test/fine.js'", "fine | ran"),
        ("'https://other.test/throws.js'", "NetworkError"),
        ("'https://other.test/broken.js'", "NetworkError"),
    ] {
        rt.eval(&format!("worker.postMessage([{given}]);"))
            .expect("post");
        let count = expected.split(" | ").count();
        assert_eq!(answers(&mut rt, count), expected, "{given}");
    }
    assert!(!net.requested().contains(&"never.js".to_owned()));
    assert_eq!(
        details(&net, "b.js"),
        "no-cors same-origin script https://page.test/dir/w.js https://page.test"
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
    module_workers_load_their_graph,
    workers_import_on_demand,
    workers_load_webassembly,
    a_worker_without_its_script_gets_a_plain_event,
    errors_in_a_running_worker_do_not_stop_it,
    options_are_read_in_order,
    only_module_workers_choose_their_credentials,
    a_redirected_worker_lives_at_its_new_address,
    imported_scripts_are_checked_like_the_standard_says,
);
