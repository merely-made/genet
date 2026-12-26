use genet_host_api::Destination;
use script_engine_api::ScriptEngine;
use script_runtime_api::NoScriptLoader;

#[path = "support/network.rs"]
mod network;

use network::{File, Network, log, read, run};

const ADD: &str = "<script>
  function make(attributes, text) {
    var script = document.createElement('script');
    for (var name in attributes) {
      if (name === 'async') script.async = attributes.async;
      else script.setAttribute(name, attributes[name]);
    }
    if (text) script.textContent = text;
    script.onload = function() { log.push('load ' + script.id); };
    script.onerror = function() { log.push('error ' + script.id); };
    return script;
  }
  function add(attributes, text) {
    return document.head.appendChild(make(attributes, text));
  }
</script>";

fn inserted_scripts_load_in_the_background<E: ScriptEngine>() {
    let net = Network::new(&[
        ("a.js", "log.push('a in ' + document.currentScript.id);"),
        ("b.js", "log.push('b');"),
    ]);
    let mut rt = net.open::<E>(ADD);
    net.answers_later.set(true);
    assert_eq!(
        run(
            &mut rt,
            "add({ id: 'one', src: 'a.js' }); add({ id: 'two', src: 'b.js' });
             add({ id: 'gone', src: 'gone.js' });
             add({ id: 'inline' }, 'log.push(document.currentScript.id)');
             log.push('end', document.currentScript);",
        ),
        "inline | end | "
    );
    net.answer(&mut rt, "b.js");
    assert_eq!(log(&mut rt), "b | load two");
    net.answer(&mut rt, "gone.js");
    assert_eq!(log(&mut rt), "error gone");
    net.answer(&mut rt, "a.js");
    assert_eq!(log(&mut rt), "a in one | load one");
}

fn scripts_without_async_keep_their_order<E: ScriptEngine>() {
    let net = Network::new(&[
        ("1.js", "log.push(1);"),
        ("2.js", "log.push(2);"),
        ("3.js", "import './4.js'; log.push(3);"),
        ("4.js", "log.push(4);"),
        ("5.js", "log.push(5);"),
    ]);
    let mut rt = net.open::<E>(ADD);
    net.answers_later.set(true);
    let source = "add({ id: 'one', src: '1.js', async: false });
                  add({ id: 'gone', src: 'gone.js', async: false });
                  add({ id: 'two', src: '2.js', async: false });
                  add({ id: 'three', src: '3.js', type: 'module', async: false });
                  add({ id: 'five', src: '5.js' });";
    assert_eq!(run(&mut rt, source), "");
    for (url, ran) in [
        ("2.js", ""),
        ("5.js", "5 | load five"),
        ("3.js", ""),
        ("gone.js", ""),
        ("1.js", "1 | load one | error gone | 2 | load two"),
        ("4.js", "4 | 3 | load three"),
    ] {
        net.answer(&mut rt, url);
        assert_eq!(log(&mut rt), ran, "{url}");
    }
}

fn inserted_module_scripts_load_their_graph<E: ScriptEngine>() {
    let net = Network::new(&[
        (
            "main.js",
            "import { n } from './dep.js'; log.push('main ' + n);",
        ),
        (
            "dep.js",
            "export let n = 1; log.push(typeof document.currentScript, document.currentScript);",
        ),
        ("orphan.js", "import './gone.js';"),
        ("broken.js", "let let = 1;"),
        ("throws.js", "throw new Error('from a module');"),
    ]);
    let mut rt = net.open::<E>(ADD);
    assert_eq!(
        run(
            &mut rt,
            "add({ id: 'm', type: 'module', src: 'main.js' }); log.push('added');"
        ),
        "added | object |  | main 1 | load m"
    );
    assert_eq!(
        run(
            &mut rt,
            "add({ id: 'i', type: 'module' }, \"import './dep.js'; log.push('inline')\"); log.push('added');"
        ),
        "added | inline",
        "an inline module script has no load event"
    );
    for (name, seen) in [
        ("orphan.js", "error orphan.js"),
        ("gone.js", "error gone.js"),
    ] {
        let source = format!("add({{ id: '{name}', type: 'module', src: '{name}' }});");
        assert_eq!(run(&mut rt, &source), seen);
    }
    for (name, message) in [("broken.js", "SyntaxError"), ("throws.js", "from a module")] {
        let source = format!("add({{ id: '{name}', type: 'module', src: '{name}' }});");
        let seen = run(&mut rt, &source);
        assert!(
            seen.starts_with("uncaught ") && seen.contains(message),
            "{seen}"
        );
        assert!(seen.ends_with(&format!(" | load {name}")), "{seen}");
    }
}

fn a_script_starts_when_it_is_complete<E: ScriptEngine>() {
    let net = Network::new(&[("a.js", "log.push('a');"), ("b.js", "log.push('b');")]);
    let mut rt = net.open::<E>(ADD);
    assert_eq!(run(&mut rt, "window.s = add({ id: 's' });"), "");
    assert_eq!(run(&mut rt, "s.src = 'a.js';"), "a | load s");
    assert_eq!(
        run(&mut rt, "s.src = 'b.js'; s.textContent = 'log.push(1)';"),
        ""
    );
    assert_eq!(
        run(
            &mut rt,
            "window.t = add({ id: 't' }); t.append('log.push(', '2)');"
        ),
        "2"
    );
    assert_eq!(
        run(&mut rt, "document.body.append(s, t);"),
        "",
        "a script runs once"
    );
    assert_eq!(
        run(
            &mut rt,
            "var u = make({ id: 'u', src: 'b.js' }), box = document.createElement('div');
             box.append(u); log.push('detached'); document.body.append(box);",
        ),
        "detached | b | load u"
    );
    assert_eq!(
        run(
            &mut rt,
            "add({ id: 'empty', src: '' }); add({ id: 'bad', src: 'https://:bad' }); log.push('later');"
        ),
        "later | error empty | error bad"
    );
    assert_eq!(
        run(
            &mut rt,
            "document.body.innerHTML = '<script>log.push(3)</scr' + 'ipt>'; document.body.append(document.body.firstChild);"
        ),
        "",
        "markup from innerHTML never runs"
    );
}

fn requests_say_what_the_script_element_asks_for<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let mut rt = net.open::<E>(ADD);
    net.answers_later.set(true);
    run(
        &mut rt,
        "add({ src: 'plain.js' });
         add({ src: 'anonymous.js', crossorigin: '' });
         add({ src: 'credentials.js', crossorigin: 'use-credentials', referrerpolicy: 'no-referrer' });
         add({ src: 'module.js', type: 'module' });
         add({ src: 'checked.js', integrity: 'sha256-AAAA' });",
    );
    for (url, mode, credentials, referrer_policy) in [
        ("plain.js", "no-cors", "include", ""),
        ("anonymous.js", "cors", "same-origin", ""),
        ("credentials.js", "cors", "include", "no-referrer"),
        ("module.js", "cors", "same-origin", ""),
        ("checked.js", "no-cors", "include", ""),
    ] {
        let request = net.request(url);
        assert_eq!(request.destination, Destination::Script, "{url}");
        assert_eq!(request.origin, "https://page.test", "{url}");
        assert_eq!(
            (request.mode.as_str(), request.credentials.as_str()),
            (mode, credentials),
            "{url}"
        );
        assert_eq!(request.referrer_policy, referrer_policy, "{url}");
    }
    assert_eq!(net.request("checked.js").integrity, "sha256-AAAA");
}

fn refused_files_end_in_an_error_event<E: ScriptEngine>() {
    let net = Network::new(&[("checked.js", "log.push('no');")]);
    net.serve("missing.js", File::script("log.push('no');").status(404));
    net.serve(
        "image.js",
        File::script("log.push('no');").mime("image/png"),
    );
    net.serve("table.js", File::script("log.push('no');").mime("text/csv"));
    net.serve(
        "plain.js",
        File::script("log.push('plain');").mime("text/plain"),
    );
    net.serve(
        "html.js",
        File::script("log.push('html');").mime("text/html"),
    );
    let mut rt = net.open::<E>(ADD);
    for (attributes, seen) in [
        ("id: 1, src: 'missing.js'", "error 1"),
        ("id: 2, src: 'image.js'", "error 2"),
        ("id: 3, src: 'table.js'", "error 3"),
        ("id: 4, src: 'plain.js'", "plain | load 4"),
        ("id: 5, src: 'html.js'", "html | load 5"),
        ("id: 6, src: 'plain.js', type: 'module'", "error 6"),
        (
            "id: 7, src: 'checked.js', integrity: 'sha256-AAAA'",
            "error 7",
        ),
    ] {
        assert_eq!(run(&mut rt, &format!("add({{ {attributes} }});")), seen);
    }
}

fn scripts_from_files_are_checked_by_the_page<E: ScriptEngine>() {
    let net = Network::new(&[("file:///site/a.js", "log.push('a');")]);
    let mut rt = net.page::<E>();
    rt.set_base_url("file:///site/index.html").unwrap();
    rt.parse_document_interleaved(ADD, &NoScriptLoader);
    for (id, integrity, seen) in [
        (
            "own",
            "sha256-gGWZjZZRC4OcSKT5Xn2uKW6oTkKWJXSQ3QBUcrzcppA=",
            "a | load own",
        ),
        ("other", "sha256-AAAA", "error other"),
    ] {
        let source = format!("add({{ id: '{id}', src: 'a.js', integrity: '{integrity}' }});");
        assert_eq!(run(&mut rt, &source), seen);
    }
    let requests = net.requests.borrow();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|(_, request)| request.is_plain_get()));
}

fn waiting_scripts_are_kept_until_they_ran<E: ScriptEngine>() {
    let net = Network::new(&[
        ("a.js", "log.push('a');"),
        ("b.js", "log.push('b in ' + document.currentScript.id);"),
        ("c.js", "log.push('c');"),
        ("d.js", "import './e.js'; log.push('d');"),
        ("e.js", "log.push('e');"),
    ]);
    net.answers_later.set(true);
    let page = format!("{ADD}<p></p><script async src='c.js'></script>");
    let mut rt = net.open::<E>(&page);
    run(
        &mut rt,
        "add({ id: 'one', src: 'a.js' }).remove();
         (function() {
           var box = document.body.appendChild(document.createElement('div'));
           box.appendChild(make({ id: 'two', src: 'b.js' }));
           box.remove();
         })();
         add({ id: 'four', src: 'd.js', type: 'module' }).remove();
         document.body.textContent = '';",
    );
    let kept = {
        rt.collect_garbage();
        rt.collect_garbage();
        rt.host().borrow().dom.live_node_count()
    };
    for (url, ran) in [
        ("a.js", "a | load one"),
        ("b.js", "b in two | load two"),
        ("c.js", "c"),
        ("d.js", ""),
        ("e.js", "e | d | load four"),
    ] {
        net.answer(&mut rt, url);
        assert_eq!(log(&mut rt), ran, "{url}");
        rt.collect_garbage();
    }
    rt.collect_garbage();
    let left = rt.host().borrow().dom.live_node_count();
    assert!(left + 5 <= kept, "{left} of {kept} nodes are left");
}

fn another_site_keeps_its_errors_to_itself<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let failing = File::script("var secret = 'in the script'; throw new Error(secret);");
    net.serve(
        "https://other.test/muted.js",
        failing.clone().kind("opaque"),
    );
    net.serve("https://other.test/shared.js", failing.kind("cors"));
    let mut rt = net.open::<E>(ADD);
    let source = "window.addEventListener('error', function(e) {
                    log.push(e.filename, e.lineno, e.colno, String(e.error));
                  });
                  add({ id: 'muted', src: 'https://other.test/muted.js' });";
    assert_eq!(
        run(&mut rt, source),
        "uncaught Script error. |  | 0 | 0 | null | load muted"
    );
    assert_eq!(
        run(
            &mut rt,
            "add({ id: 'shared', src: 'https://other.test/shared.js', crossorigin: '' });"
        ),
        "uncaught Error: in the script | https://other.test/shared.js | 0 | 0 | \
         Error: in the script | load shared"
    );
}

fn frames_run_their_scripts_like_pages_do<E: ScriptEngine>() {
    let net = Network::new(&[
        ("block.js", "log.push('block ' + document.readyState);"),
        ("defer.js", "log.push('defer ' + document.readyState);"),
        (
            "module.js",
            "import './dep.js'; log.push('module ' + document.readyState);",
        ),
        ("dep.js", "log.push('dep');"),
    ]);
    let mut rt = net.open::<E>(
        "<iframe id=f srcdoc=\"<script>
             window.log = parent.log;
             document.addEventListener('DOMContentLoaded', function() { log.push('content'); });
             document.addEventListener('error', function(e) { log.push('error ' + e.target.id); }, true);
             window.addEventListener('load', function() { log.push('load ' + document.readyState); });
           </script>
           <script defer src=defer.js></script><script type=module src=module.js></script>
           <script id=gone src=gone.js></script>
           <script src=block.js></script><p id=last></p>
           <script>log.push(document.getElementById('last') ? 'found' : 'missing');</script>\"></iframe>
         <script>
           document.getElementById('f').addEventListener('load', function() { log.push('frame'); });
           window.addEventListener('load', function() { log.push('page'); });
         </script>",
    );
    assert_eq!(
        log(&mut rt),
        "error gone | block loading | found | defer interactive | dep | module interactive | content | \
         load complete | frame | page"
    );
}

fn the_load_event_waits_for_images_that_are_not_lazy<E: ScriptEngine>() {
    let net = Network::new(&[]);
    net.answers_later.set(true);
    let mut rt = net.open::<E>(
        "<img id=one src=one.png><img id=two src=two.png loading=LAZY><script>
           document.addEventListener('error', function(e) { log.push('error ' + e.target.id); }, true);
           window.addEventListener('load', function() { log.push('page'); });
         </script>",
    );
    let mut heard = |answered: Option<&str>| {
        if let Some(url) = answered {
            net.answer(&mut rt, url);
        }
        rt.run_timers(64, 10_000.0).expect("tasks");
        log(&mut rt)
    };
    assert_eq!(heard(None), "");
    assert_eq!(heard(Some("one.png")), "error one | page");
    assert_eq!(heard(Some("two.png")), "error two");
}

fn opening_a_document_forgets_its_listeners<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let mut rt = net.open::<E>("<p id=p>text</p><div id=host></div>");
    let source = "
        window.seen = [];
        window.p = document.getElementById('p');
        window.deep = document.getElementById('host').attachShadow({ mode: 'open' }).appendChild(document.createElement('b'));
        window.loose = document.createElement('i');
        [window, document, document.documentElement, p, deep, loose].forEach(function(target, index) {
          target.addEventListener('ping', function() { seen.push(index); });
          target.onfocus = function() { seen.push('focus ' + index); };
        });
        function ping() {
          [window, document, document.documentElement, p, deep, loose].forEach(function(target) {
            if (target) { target.dispatchEvent(new Event('ping')); target.dispatchEvent(new Event('focus')); }
          });
          return seen.splice(0).join();
        }";
    rt.eval(source).expect("listeners");
    assert_eq!(
        read(&mut rt, "ping()"),
        "0,focus 0,1,focus 1,2,focus 2,3,focus 3,4,focus 4,5,focus 5"
    );
    rt.eval(
        "var opened = document.open() === document; document.write('<p>new'); document.close();",
    )
    .expect("open");
    assert_eq!(read(&mut rt, "ping()"), "5,focus 5");
    assert_eq!(
        read(
            &mut rt,
            "opened + ' ' + document.onfocus + ' ' + window.onfocus"
        ),
        "true null null"
    );
    rt.eval("document.addEventListener('ping', function() { seen.push('new'); });")
        .expect("listener");
    assert_eq!(read(&mut rt, "ping()"), "new,5,focus 5");
}

fn requests_wait_while_all_connections_are_busy<E: ScriptEngine>() {
    let net = Network::new(&[
        ("1", "one"),
        ("2", "two"),
        ("3", "three"),
        ("4", "four"),
        ("s.js", "log.push('script');"),
    ]);
    let mut rt = net.open::<E>(ADD);
    net.room.set(1);
    net.answers_later.set(true);
    run(
        &mut rt,
        "function get(name, signal) {
           return fetch(name, { signal: signal }).then(function(r) { return r.text(); })
             .then(function(text) { log.push(text); }, function(e) { log.push(name + ' ' + e.name); });
         }
         window.stop = new AbortController();
         get('1'); get('2'); get('3', stop.signal); get('4'); add({ id: 's', src: 's.js' });",
    );
    assert_eq!(net.requested(), ["1"]);
    assert_eq!(rt.pending_fetches(), 5);
    assert_eq!(run(&mut rt, "stop.abort();"), "3 AbortError");
    assert!(
        net.cancelled.borrow().is_empty(),
        "it never reached the host"
    );
    net.room.set(2);
    net.answer(&mut rt, "1");
    assert_eq!(log(&mut rt), "one");
    assert_eq!(net.requested(), ["1", "2", "4"]);
    net.room.set(1);
    net.answers_later.set(false);
    net.answer(&mut rt, "4");
    assert_eq!(log(&mut rt), "four");
    assert_eq!(net.requested(), ["1", "2", "4", "s.js"]);
    net.answer(&mut rt, "2");
    assert_eq!(log(&mut rt), "two | script | load s");
    assert_eq!(rt.pending_fetches(), 0);
}

fn script_elements_have_the_standard_members<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let mut rt = net.open::<E>(
        "<script id=parsed>window.duringParsing = document.currentScript.async;</script>",
    );
    for (expression, value) in [
        ("duringParsing", "false"),
        ("document.getElementById('parsed').async", "false"),
        (
            "var s = document.createElement('script'); s.async + ' ' + s.hasAttribute('async')",
            "true false",
        ),
        (
            "s.async = false; s.async + ' ' + s.hasAttribute('async')",
            "false false",
        ),
        (
            "s.setAttribute('async', ''); s.removeAttribute('async'); s.async",
            "false",
        ),
        (
            "s.append('a', document.createElement('b'), 'c'); s.text",
            "ac",
        ),
        ("s.text = 'x'; s.childNodes.length + s.textContent", "1x"),
        (
            "['classic', 'module', 'importmap', 'speculationrules', 'text/javascript', '']
               .map(function(type) { return HTMLScriptElement.supports(type); }).join()",
            "true,true,true,false,false,false",
        ),
        ("s.cloneNode(true).text", "x"),
    ] {
        assert_eq!(read(&mut rt, expression), value, "{expression}");
    }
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
    inserted_scripts_load_in_the_background,
    scripts_without_async_keep_their_order,
    inserted_module_scripts_load_their_graph,
    a_script_starts_when_it_is_complete,
    requests_say_what_the_script_element_asks_for,
    refused_files_end_in_an_error_event,
    scripts_from_files_are_checked_by_the_page,
    waiting_scripts_are_kept_until_they_ran,
    another_site_keeps_its_errors_to_itself,
    frames_run_their_scripts_like_pages_do,
    the_load_event_waits_for_images_that_are_not_lazy,
    opening_a_document_forgets_its_listeners,
    requests_wait_while_all_connections_are_busy,
    script_elements_have_the_standard_members,
);
