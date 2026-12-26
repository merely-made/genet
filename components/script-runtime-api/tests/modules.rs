use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchOutcome, NoScriptLoader};

#[path = "support/network.rs"]
mod network;

use network::{File, Network, PAGE, log, read, resolve, run};

const LISTEN: &str = "<script>['load', 'error'].forEach(function(type) {
    document.addEventListener(type, function(e) { log.push(e.target.id + ' ' + type); }, true);
  });</script>";

fn a_graph_loads_each_file_once_and_runs_dependencies_first<E: ScriptEngine>() {
    let net = Network::new(&[
        ("a.js", "import './b.js'; import './c.js'; log.push('a');"),
        (
            "b.js",
            "import { d } from './deep/d.js'; log.push('b' + d);",
        ),
        (
            "c.js",
            "import { d } from './deep/d.js'; log.push('c' + d);",
        ),
        (
            "deep/d.js",
            "import '../a.js'; export let d = 1; log.push('d');",
        ),
    ]);
    let mut rt = net.open::<E>(
        "<script type=module src=a.js></script><script type=module src=./a.js></script>\
         <script type=module>import './c.js'; log.push('inline');</script>",
    );
    assert_eq!(log(&mut rt), "d | b1 | c1 | a | inline");
    assert_eq!(net.requested(), ["a.js", "c.js", "b.js", "deep/d.js"]);
}

fn import_calls_work_at_any_time<E: ScriptEngine>() {
    let net = Network::new(&[
        (
            "a.js",
            "export let n = 1; export default 'A'; log.push('ran a');",
        ),
        ("b.js", "import * as a from './a.js'; export { a };"),
    ]);
    let mut rt = net.open::<E>("<script type=module>import './a.js';</script>");
    assert_eq!(log(&mut rt), "ran a");
    assert_eq!(
        run(
            &mut rt,
            "import('./a.js').then(function(ns) { window.a = ns; log.push(ns.default + ns.n); });
             log.push('called');
             setTimeout(function() { log.push('task'); }, 0);",
        ),
        "called | A1 | task",
        "a loaded module is ready before the next task"
    );
    assert_eq!(
        run(
            &mut rt,
            "setTimeout(function() {
               import('./b.js').then(function(ns) { log.push(ns.a === a, Object.keys(ns.a)); });
             }, 5);",
        ),
        "true | default,n"
    );
    assert_eq!(net.requested(), ["a.js", "b.js"]);
}

fn failed_imports_reject_with_the_right_error<E: ScriptEngine>() {
    let net = Network::new(&[
        ("broken.js", "let let = 1;"),
        ("broken-parent.js", "import './broken.js';"),
        ("throws.js", "throw new RangeError('from module');"),
        ("no-export.js", "import { missing } from './empty.js';"),
        ("empty.js", ""),
        ("orphan.js", "import './not-there.js';"),
        ("bare.js", "import 'bare';"),
        (
            "attribute.js",
            "import './empty.js' with { type: 'nonsense' };",
        ),
    ]);
    net.serve("html.js", File::script("log.push('no');").mime("text/html"));
    net.serve("gone.js", File::script("log.push('no');").status(404));
    let mut rt = net.open::<E>(
        "<script>
           function attempt(specifier) {
             return import(specifier).then(
               function() { log.push(specifier + ' loaded'); },
               function(e) {
                 var kind = [TypeError, SyntaxError, RangeError].filter(function(k) { return e instanceof k; });
                 log.push(specifier + ' ' + (kind.length ? kind[0].name : e));
                 return e;
               });
           }
         </script>",
    );
    for (specifier, error) in [
        ("./gone.js", "TypeError"),
        ("./html.js", "TypeError"),
        ("./not-there.js", "TypeError"),
        ("./orphan.js", "TypeError"),
        ("bare", "TypeError"),
        ("./bare.js", "TypeError"),
        ("https://:bad", "TypeError"),
        ("./attribute.js", "TypeError"),
        ("./broken.js", "SyntaxError"),
        ("./broken-parent.js", "SyntaxError"),
        ("./no-export.js", "SyntaxError"),
        ("./throws.js", "RangeError"),
    ] {
        assert_eq!(
            run(&mut rt, &format!("attempt('{specifier}');")),
            format!("{specifier} {error}")
        );
    }
    assert_eq!(
        run(
            &mut rt,
            "Promise.all(['./broken.js', './broken-parent.js', './bare.js', './bare.js'].map(attempt))
               .then(function(all) { log.length = 0; log.push(all[0] === all[1], all[2] === all[3]); });",
        ),
        "true | true",
        "a file that can never link gives every importer one error object"
    );
}

fn a_file_that_failed_is_asked_for_again<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let mut rt = net.open::<E>("");
    let attempt = "import('./late.js').then(
        function(ns) { log.push(ns.default); }, function() { log.push('failed'); });";
    assert_eq!(run(&mut rt, attempt), "failed");
    net.serve("late.js", File::script("export default 'here now';"));
    assert_eq!(run(&mut rt, attempt), "here now");
    assert_eq!(net.requested(), ["late.js", "late.js"]);
}

fn answers_may_arrive_later_and_in_any_order<E: ScriptEngine>() {
    let net = Network::new(&[
        ("a.js", "import './b.js'; import './c.js'; log.push('a');"),
        ("b.js", "import './d.js'; log.push('b');"),
        ("c.js", "log.push('c');"),
        ("d.js", "log.push('d');"),
    ]);
    net.answers_later.set(true);
    let mut rt = net.open::<E>("");
    let start = "import('./a.js').then(function() { log.push('done'); });";
    assert_eq!(run(&mut rt, start), "");
    assert_eq!(run(&mut rt, start), "");
    assert_eq!(net.requested(), ["a.js"], "two callers share one request");
    assert_eq!(rt.pending_fetches(), 1);
    net.answer(&mut rt, "a.js");
    assert_eq!(net.requested(), ["a.js", "b.js", "c.js"]);
    assert_eq!(rt.pending_fetches(), 2);
    net.answer(&mut rt, "c.js");
    net.answer(&mut rt, "b.js");
    assert_eq!(log(&mut rt), "");
    net.answer(&mut rt, "d.js");
    assert_eq!(log(&mut rt), "d | b | c | a | done | done");
    assert_eq!(rt.pending_fetches(), 0);
}

fn a_streamed_file_is_read_to_its_end<E: ScriptEngine>() {
    let net = Network::new(&[]);
    net.answers_later.set(true);
    let mut rt = net.open::<E>("");
    let head = || File::script("").outcome(&resolve("s.js"));
    let import = "import('./s.js').then(
        function(ns) { log.push(ns.default); }, function(e) { log.push(e.name); });";
    run(&mut rt, import);
    let id = net.id("s.js");
    rt.start_stream(id, head()).unwrap();
    rt.push_chunk(id, b"\xef\xbb\xbfexport default 'caf")
        .unwrap();
    rt.push_chunk(id, b"\xc3").unwrap();
    rt.push_chunk(id, b"\xa9';").unwrap();
    assert_eq!(net.chunks_wanted.get(), 4, "asks again after every part");
    assert_eq!(log(&mut rt), "");
    rt.close_stream(id).unwrap();
    assert_eq!(log(&mut rt), "café");

    run(&mut rt, &import.replace("s.js", "cut.js"));
    let id = net.id("cut.js");
    rt.start_stream(id, head()).unwrap();
    rt.push_chunk(id, b"export default 1;").unwrap();
    rt.error_stream(id).unwrap();
    assert_eq!(log(&mut rt), "TypeError");
}

fn requests_wait_for_room<E: ScriptEngine>() {
    let net = Network::new(&[
        (
            "a.js",
            "import './b.js'; import './c.js'; import './d.js'; log.push('a');",
        ),
        ("b.js", ""),
        ("c.js", ""),
        ("d.js", ""),
    ]);
    net.answers_later.set(true);
    net.room.set(2);
    let mut rt = net.open::<E>("");
    run(&mut rt, "import('./a.js');");
    net.answer(&mut rt, "a.js");
    assert_eq!(net.requested(), ["a.js", "b.js"]);
    assert_eq!(
        rt.pending_fetches(),
        3,
        "files that wait for room count as pending"
    );
    net.room.set(1);
    net.answer(&mut rt, "b.js");
    assert_eq!(net.requested(), ["a.js", "b.js", "c.js"]);
    net.room.set(5);
    net.answer(&mut rt, "c.js");
    net.answer(&mut rt, "d.js");
    assert_eq!(log(&mut rt), "a");
}

fn the_parser_waits_for_files_under_way<E: ScriptEngine>() {
    for waits in [true, false] {
        let net = Network::new(&[
            ("a.js", "import './b.js'; log.push('a');"),
            ("b.js", "log.push('b ' + document.readyState);"),
        ]);
        net.answers_later.set(true);
        net.answers_when_waited_for.set(waits);
        let mut rt = net.page::<E>();
        rt.parse_document_interleaved(
            "<script type=module src=a.js></script><script>log.push('inline');</script>",
            &NoScriptLoader,
        );
        assert_eq!(log(&mut rt), "inline | b interactive | a");
        assert_eq!(net.cancelled.borrow().len(), if waits { 0 } else { 2 });
        assert_eq!(rt.pending_fetches(), 0);
        assert_eq!(net.requested(), ["a.js", "b.js"]);
    }
}

fn import_meta_names_the_module<E: ScriptEngine>() {
    let show = "log.push(import.meta.url, import.meta.resolve('./x.js'));";
    let net = Network::new(&[("sub/a.js", show), ("frag.js", show)]);
    net.serve(
        "moved.js",
        File::script(show).redirected_to("https://cdn.test/lib/m.js"),
    );
    let mut rt = net.open::<E>(
        "<script type=module>log.push(import.meta.url, Object.keys(import.meta)); window.meta = import.meta;</script>\
         <script type=module src=sub/a.js></script><script type=module src=moved.js></script>",
    );
    assert_eq!(
        log(&mut rt),
        format!(
            "{PAGE} | url,resolve | {} | {} | https://cdn.test/lib/m.js | https://cdn.test/lib/x.js",
            resolve("sub/a.js"),
            resolve("sub/x.js"),
        )
    );
    assert_eq!(
        run(&mut rt, "import('./frag.js#one'); import('./frag.js#two');"),
        format!(
            "{0}#one | {1} | {0}#two | {1}",
            resolve("frag.js"),
            resolve("x.js")
        ),
        "the fragment is part of a module's address"
    );
    assert_eq!(
        read(
            &mut rt,
            "var r = meta.resolve, errors = [];
             ['bare', '', Symbol()].forEach(function(s) { try { r(s); } catch (e) { errors.push(e instanceof TypeError); } });
             try { new r('./x'); } catch (e) { errors.push(e instanceof TypeError); }
             [r.name, r.length, 'prototype' in r, r({ toString: function() { return '/y.js'; } }), errors].join(' ')",
        ),
        "resolve 1 false https://page.test/y.js true,true,true,true"
    );
}

fn requests_carry_the_scripts_options<E: ScriptEngine>() {
    let net = Network::new(&[
        ("plain.js", "import './plain-child.js';"),
        ("plain-child.js", ""),
        ("full.js", "import './full-child.js';"),
        ("full-child.js", "import './full-grandchild.js';"),
        ("full-grandchild.js", "import('./called.js');"),
        ("called.js", "log.push('called');"),
    ]);
    net.serve(
        "full-child.js",
        File::script("import './full-grandchild.js';").header("Referrer-Policy", "bogus, origin"),
    );
    let mut rt = net.open::<E>(
        "<script type=module src=plain.js></script>\
         <script type=module src=full.js crossorigin=use-credentials referrerpolicy=same-origin></script>",
    );
    assert_eq!(log(&mut rt), "called");
    let seen = |url: &str| {
        let request = net.request(url);
        assert_eq!(
            (request.method.as_str(), request.mode.as_str()),
            ("GET", "cors")
        );
        (
            request.credentials,
            request.referrer,
            request.referrer_policy,
        )
    };
    let of = |credentials: &str, referrer: &str, policy: &str| {
        (credentials.to_owned(), resolve(referrer), policy.to_owned())
    };
    assert_eq!(seen("plain.js"), of("same-origin", PAGE, ""));
    assert_eq!(seen("plain-child.js"), of("same-origin", "plain.js", ""));
    assert_eq!(seen("full.js"), of("include", PAGE, "same-origin"));
    assert_eq!(
        seen("full-child.js"),
        of("include", "full.js", "same-origin")
    );
    assert_eq!(
        seen("full-grandchild.js"),
        of("include", "full-child.js", "origin"),
        "a response's own policy replaces the element's"
    );
    assert_eq!(
        seen("called.js"),
        of("include", "full-grandchild.js", "origin")
    );
}

fn a_module_with_another_digest_is_refused<E: ScriptEngine>() {
    let good = "sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
    let net = Network::new(&[
        ("empty.js", ""),
        ("other.js", "log.push('no');"),
        (
            "parent.js",
            "import './empty.js'; import './third.js'; log.push('parent');",
        ),
        ("third.js", ""),
    ]);
    let mut rt = net.open::<E>(&format!(
        "{LISTEN}<script type=module id=empty src=empty.js integrity={good}></script>\
         <script type=module id=other src=other.js integrity={good}></script>",
    ));
    assert_eq!(log(&mut rt), "empty load | other error");
    assert_eq!(net.request("empty.js").integrity, good);
    rt.eval("window.log = [];").unwrap();
    run(&mut rt, "import('./parent.js');");
    assert_eq!(net.request("third.js").integrity, "");
}

fn elements_hear_how_their_module_went<E: ScriptEngine>() {
    let net = Network::new(&[
        ("ok.js", "log.push('ok ran');"),
        ("throws.js", "throw new Error('thrown');"),
        ("broken.js", "let let;"),
        ("orphan.js", "import './not-there.js';"),
        (
            "waits.js",
            "await new Promise(function() {}); log.push('no');",
        ),
    ]);
    let script = |name: &str| format!("<script type=module id={name} src={name}.js></script>");
    let page: String = ["ok", "throws", "orphan", "not-there", "waits"]
        .into_iter()
        .map(script)
        .collect();
    let mut rt = net.open::<E>(&format!("{LISTEN}{page}"));
    assert_eq!(
        log(&mut rt),
        "ok ran | ok load | uncaught Error: thrown | throws load | orphan error | not-there error | waits load"
    );
    let page = LISTEN.to_owned() + &script("broken") + "<script type=module id=blank src></script>";
    let mut rt = net.open::<E>(&page);
    let log = log(&mut rt);
    let parts: Vec<_> = log.split(" | ").collect();
    assert!(parts[0].starts_with("uncaught "), "{log}");
    assert_eq!(parts[1..], ["broken load", "blank error"]);
}

fn modules_may_import_themselves_and_run_once<E: ScriptEngine>() {
    let net = Network::new(&[(
        "self.js",
        "log.push('start');
         import('./self.js').then(function(ns) { log.push('self ' + ns.ready); });
         export let ready = false; ready = true;",
    )]);
    let mut rt = net.open::<E>("<script type=module src=self.js></script>");
    assert_eq!(log(&mut rt), "start | self true");
    assert_eq!(
        run(
            &mut rt,
            "import('./self.js').then(function(ns) { log.push(ns.ready); });"
        ),
        "true"
    );
}

fn module_scripts_added_by_script_run_when_ready<E: ScriptEngine>() {
    let net = Network::new(&[("a.js", "log.push('a ' + document.currentScript);")]);
    let mut rt = net.open::<E>("<body></body>");
    assert_eq!(
        run(
            &mut rt,
            "function add(src, text) {
               var s = document.createElement('script'); s.type = 'module';
               if (src) s.src = src; else s.textContent = text;
               s.onload = function() { log.push('load'); };
               document.body.appendChild(s);
             }
             add('', 'log.push(\"inline\");'); add('a.js'); log.push('added');",
        ),
        "added | inline | a null | load"
    );
}

fn an_inserted_script_starts_once_it_has_text<E: ScriptEngine>() {
    let net = Network::new(&[("a.js", "log.push('a');")]);
    let mut rt = net.open::<E>("<body></body>");
    assert_eq!(
        run(
            &mut rt,
            "function add(type) {
               var s = document.createElement('script'); s.type = type;
               document.body.appendChild(s);
               return s;
             }
             var map = add('importmap'), module = add('text/javascript');
             map.innerHTML = '{\"imports\": {\"bare\": \"./a.js\"}}';
             module.type = 'module';
             module.textContent = 'import \"bare\";';",
        ),
        "a"
    );
}

fn data_and_blob_addresses_are_modules_too<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let mut rt = net.open::<E>("");
    assert_eq!(
        run(
            &mut rt,
            "import('data:text/javascript,export default 1').then(function(ns) { log.push(ns.default); });
             import('data:text/plain,export default 1').catch(function(e) { log.push(e.name); });
             var url = URL.createObjectURL(new Blob(['export default 2'], { type: 'text/javascript' }));
             import(url).then(function(ns) { log.push(ns.default); });",
        ),
        "1 | TypeError | 2"
    );
    assert!(net.requested().is_empty());
}

fn local_files_are_modules_for_local_pages_only<E: ScriptEngine>() {
    let source = "log.push(import.meta.url); import('./b.js').then(function() { log.push('b'); });";
    let net = Network::new(&[("file:///site/a.js", source), ("file:///site/b.js", "")]);
    for file in net.files.borrow_mut().values_mut() {
        file.headers.clear();
    }
    let mut web = net.open::<E>("");
    let import = "import('file:///site/a.js').catch(function(e) { log.push(e.name); });";
    assert_eq!(run(&mut web, import), "TypeError");
    assert!(net.requested().is_empty());

    let mut rt = net.page::<E>();
    rt.set_base_url("file:///site/index.html").unwrap();
    rt.parse_document_interleaved(
        "<script type=module src=a.js crossorigin=use-credentials></script>",
        &NoScriptLoader,
    );
    rt.run_event_loop(200).unwrap();
    assert_eq!(log(&mut rt), "file:///site/a.js | b");
    let requests = net.requests.borrow();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|(_, request)| request.is_plain_get()));
}

fn without_a_page_loader_imports_fail<E: ScriptEngine>() {
    let mut rt = script_runtime_api::Runtime::<E>::new().unwrap();
    rt.set_base_url(PAGE).unwrap();
    assert_eq!(
        run(
            &mut rt,
            "var log = []; import('./a.js').catch(function(e) { log.push(e.name); });"
        ),
        "TypeError"
    );
}

fn an_ended_fetch_id_is_ignored<E: ScriptEngine>() {
    let net = Network::new(&[("a.js", "log.push('ran');")]);
    net.answers_later.set(true);
    let mut rt = net.open::<E>("");
    run(&mut rt, "import('./a.js');");
    net.answer(&mut rt, "a.js");
    assert_eq!(log(&mut rt), "ran");
    let id = net.id("a.js");
    rt.settle_fetch(id, FetchOutcome::network_error()).unwrap();
    rt.push_chunk(id, b"x").unwrap();
    rt.close_stream(id).unwrap();
    rt.fail_all_pending("offline");
    assert_eq!(log(&mut rt), "");
}

fn failing_everything_settles_imports<E: ScriptEngine>() {
    let net = Network::new(&[]);
    net.answers_later.set(true);
    let mut rt = net.open::<E>("");
    run(
        &mut rt,
        "import('./a.js').catch(function(e) { log.push(e.name); });",
    );
    rt.fail_all_pending("offline");
    assert_eq!(log(&mut rt), "TypeError");
    assert_eq!(rt.pending_fetches(), 0);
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
    a_graph_loads_each_file_once_and_runs_dependencies_first,
    import_calls_work_at_any_time,
    failed_imports_reject_with_the_right_error,
    a_file_that_failed_is_asked_for_again,
    answers_may_arrive_later_and_in_any_order,
    a_streamed_file_is_read_to_its_end,
    requests_wait_for_room,
    the_parser_waits_for_files_under_way,
    import_meta_names_the_module,
    requests_carry_the_scripts_options,
    a_module_with_another_digest_is_refused,
    elements_hear_how_their_module_went,
    modules_may_import_themselves_and_run_once,
    module_scripts_added_by_script_run_when_ready,
    an_inserted_script_starts_once_it_has_text,
    data_and_blob_addresses_are_modules_too,
    local_files_are_modules_for_local_pages_only,
    without_a_page_loader_imports_fail,
    an_ended_fetch_id_is_ignored,
    failing_everything_settles_imports,
);
