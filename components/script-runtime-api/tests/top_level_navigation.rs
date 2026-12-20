use std::cell::{Cell, RefCell};
use std::rc::Rc;

use script_engine_api::{MAIN_REALM, RealmId, ScriptEngine};
use script_runtime_api::{
    FetchHandler, FetchOutcome, FetchRequest, NoScriptLoader, Runtime, ScriptResourceLoader,
};

#[derive(Clone, Default)]
struct Journal(Rc<RefCell<Vec<String>>>);

impl Journal {
    fn read(&self) -> String {
        self.0.borrow().join(",")
    }
    fn clear(&self) {
        self.0.borrow_mut().clear();
    }
}

impl FetchHandler for Journal {
    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        if let Some((_, entry)) = request.url.split_once("/log/") {
            self.0.borrow_mut().push(entry.to_owned());
        }
        FetchOutcome::network_error()
    }
}

struct Pages;

impl Pages {
    fn page(name: &str) -> String {
        format!(
            "<body><p id=mark>{name}</p><script>\
             window.__page = '{name}';\
             function note(e) {{ fetch('https://top.test/log/{name}:' + e); }}\
             window.addEventListener('load', function(){{ note('load'); }});\
             window.addEventListener('pagehide', function(){{ note('pagehide'); }});\
             window.addEventListener('unload', function(){{ note('unload'); }});\
             </script></body>"
        )
    }
}

impl ScriptResourceLoader for Pages {
    fn load(&self, url: &str) -> Option<String> {
        let name = url
            .strip_prefix("https://top.test/")?
            .strip_suffix(".html")?;
        Some(Pages::page(name))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryReply {
    Normal,
    NetworkError,
    NoContent,
    ResetContent,
    Redirect,
}

struct HistoryPages(Rc<Cell<HistoryReply>>);

impl ScriptResourceLoader for HistoryPages {
    fn load(&self, url: &str) -> Option<String> {
        Pages.load(url.split('#').next().unwrap_or(url))
    }

    fn load_document(&self, url: &str) -> Option<FetchOutcome> {
        if !url.starts_with("https://top.test/one.html") {
            return None;
        }
        match self.0.get() {
            HistoryReply::Normal => None,
            HistoryReply::NetworkError => Some(FetchOutcome::network_error()),
            HistoryReply::NoContent | HistoryReply::ResetContent => Some(FetchOutcome {
                network_error: false,
                status: if self.0.get() == HistoryReply::NoContent { 204 } else { 205 },
                status_text: String::new(),
                response_type: "basic".into(),
                url: url.into(),
                redirected: false,
                headers: vec![],
                body: vec![],
            }),
            HistoryReply::Redirect => Some(FetchOutcome {
                network_error: false,
                status: 200,
                status_text: "OK".into(),
                response_type: "basic".into(),
                url: "https://top.test/final.html".into(),
                redirected: true,
                headers: vec![("Content-Type".into(), "text/html".into())],
                body: Pages::page("final").into_bytes(),
            }),
        }
    }
}

fn history_runtime<E: ScriptEngine>(reply: &Rc<Cell<HistoryReply>>) -> Runtime<E> {
    let journal = Journal::default();
    let mut runtime = runtime::<E>(&journal);
    runtime.set_script_resource_loader(Box::new(HistoryPages(reply.clone())));
    runtime.eval(r#"
        history.pushState({ page: 'A' }, '', 'https://top.test/one.html#saved');
        location.href = 'https://top.test/two.html';
    "#).expect("open B after stateful A");
    runtime.run_event_loop(100).expect("B navigation");
    assert_eq!(read(&mut runtime, "window.__page"), "two");
    runtime.eval("history.replaceState({ page: 'B' }, '')")
        .expect("stateful B");
    runtime
}

fn runtime<E: ScriptEngine>(journal: &Journal) -> Runtime<E> {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime
        .set_base_url("https://top.test/one.html")
        .expect("base URL");
    runtime.set_script_resource_loader(Box::new(Pages));
    runtime.set_fetch_handler(Box::new(journal.clone()));
    runtime.parse_document_interleaved(&Pages::page("one"), &NoScriptLoader);
    runtime.run_event_loop(100).expect("first load");
    runtime
}

fn park<E: ScriptEngine>(runtime: &mut Runtime<E>, name: &str) {
    let top = runtime.top_realm();
    let window = runtime
        .eval_in_realm(top, "window")
        .expect("the top realm's global this");
    runtime
        .engine_mut()
        .set_global_in_realm(MAIN_REALM, name, &window)
        .expect("park in the bootstrap realm");
}

fn bootstrap_says<E: ScriptEngine>(runtime: &mut Runtime<E>, expression: &str) -> bool {
    let value = runtime
        .engine_mut()
        .eval(&format!("String(!!({expression}))"))
        .expect(expression);
    runtime.value_to_string(&value).expect("stringify") == "true"
}

fn read<E: ScriptEngine>(runtime: &mut Runtime<E>, expression: &str) -> String {
    let value = runtime.eval(expression).expect(expression);
    runtime.value_to_string(&value).expect("stringify")
}

fn the_top_level_navigates_three_times<E: ScriptEngine>() {
    let journal = Journal::default();
    let mut runtime = runtime::<E>(&journal);

    let baseline_nodes = runtime.host().borrow().dom.live_node_count();
    assert_eq!(read(&mut runtime, "window.__page"), "one");
    assert_eq!(journal.read(), "one:load", "the first load fired once");
    journal.clear();

    park(&mut runtime, "held");
    assert!(
        bootstrap_says(&mut runtime, "held.closed === false"),
        "the parked proxy answers the cross-origin surface"
    );
    assert!(
        !bootstrap_says(
            &mut runtime,
            "(function(){try{held.document;return true;}catch(e){return false;}})()"
        ),
        "the bootstrap realm is not same-origin with the top document"
    );

    let mut seen: Vec<RealmId> = vec![runtime.top_realm()];
    for (pass, page) in ["two", "three", "four"].iter().enumerate() {
        let outgoing = runtime.top_realm();
        assert_ne!(
            outgoing, MAIN_REALM,
            "pass {pass}: the top document is never the bootstrap realm"
        );
        runtime
            .eval(&format!("location.href = 'https://top.test/{page}.html';"))
            .expect("navigate");
        runtime.run_event_loop(100).expect("navigation tasks");

        park(&mut runtime, "current");
        assert!(
            bootstrap_says(&mut runtime, "held === current"),
            "pass {pass}: the top WindowProxy is not the same object"
        );
        assert!(
            bootstrap_says(&mut runtime, "held.closed === false"),
            "pass {pass}: the parked proxy stopped answering"
        );
        assert_eq!(read(&mut runtime, "window === globalThis"), "true");
        assert_eq!(read(&mut runtime, "window.__page"), *page);
        assert_eq!(
            read(&mut runtime, "document.getElementById('mark').textContent"),
            *page
        );
        assert_eq!(
            read(&mut runtime, "location.href"),
            format!("https://top.test/{page}.html")
        );

        let incoming = runtime.top_realm();
        assert_ne!(
            incoming, outgoing,
            "pass {pass}: the realm was not replaced"
        );
        assert!(
            runtime.host_in_realm(outgoing).is_err(),
            "pass {pass}: the outgoing top realm {outgoing} was not discarded"
        );
        assert!(
            !seen.contains(&incoming),
            "pass {pass}: realm {incoming} was reused"
        );
        seen.push(incoming);
    }

    assert_eq!(
        journal.read(),
        "one:pagehide,one:unload,two:load,\
         two:pagehide,two:unload,three:load,\
         three:pagehide,three:unload,four:load",
        "unload sequence and load count"
    );

    runtime.run_event_loop(100).expect("settle");
    runtime.collect_garbage();
    let live = runtime.host().borrow().dom.live_node_count();
    assert_eq!(
        live, baseline_nodes,
        "the top arena did not return to one document's baseline"
    );
}

fn the_policy_hook_can_refuse<E: ScriptEngine>() {
    let journal = Journal::default();
    let mut runtime = runtime::<E>(&journal);
    journal.clear();
    runtime.set_top_level_navigation_policy(|url| !url.ends_with("two.html"));
    let before = runtime.top_realm();

    runtime
        .eval("location.href = 'https://top.test/two.html';")
        .expect("refused navigation");
    runtime.run_event_loop(100).expect("tasks");
    assert_eq!(runtime.top_realm(), before, "a refusal replaced the realm");
    assert_eq!(read(&mut runtime, "window.__page"), "one");
    assert_eq!(journal.read(), "", "a refusal unloaded the document");

    runtime
        .eval("location.href = 'https://top.test/three.html';")
        .expect("allowed navigation");
    runtime.run_event_loop(100).expect("tasks");
    assert_ne!(runtime.top_realm(), before);
    assert_eq!(read(&mut runtime, "window.__page"), "three");
    assert_eq!(journal.read(), "one:pagehide,one:unload,three:load");
}

fn a_top_level_fragment_keeps_the_document<E: ScriptEngine>() {
    let journal = Journal::default();
    let mut runtime = runtime::<E>(&journal);
    journal.clear();
    let realm = runtime.top_realm();
    runtime
        .eval(
            "globalThis.__hash = [];\
             window.addEventListener('hashchange', function(e){ __hash.push(e.oldURL + '>' + e.newURL); });\
             location.href = 'https://top.test/one.html#alpha';",
        )
        .expect("fragment");
    runtime.run_event_loop(20).expect("tasks");

    assert_eq!(runtime.top_realm(), realm, "a fragment replaced the realm");
    assert_eq!(read(&mut runtime, "window.__page"), "one");
    assert_eq!(
        read(&mut runtime, "location.href"),
        "https://top.test/one.html#alpha"
    );
    assert_eq!(read(&mut runtime, "location.hash"), "#alpha");
    assert_eq!(read(&mut runtime, "__hash.length"), "1");
    assert_eq!(
        read(&mut runtime, "__hash[0]"),
        "https://top.test/one.html>https://top.test/one.html#alpha"
    );
    assert_eq!(journal.read(), "", "a fragment navigation unloaded nothing");
}

fn top_level_history_joins_and_traverses<E: ScriptEngine>() {
    let journal = Journal::default();
    let mut runtime = runtime::<E>(&journal);

    runtime
        .eval("location.href = 'https://top.test/two.html';")
        .expect("push");
    runtime.run_event_loop(100).expect("tasks");
    runtime
        .eval("location.replace('https://top.test/three.html');")
        .expect("replace");
    runtime.run_event_loop(100).expect("tasks");
    assert_eq!(read(&mut runtime, "window.__page"), "three");

    runtime.eval("history.back();").expect("back");
    runtime.run_event_loop(100).expect("tasks");
    assert_eq!(
        read(&mut runtime, "location.href"),
        "https://top.test/one.html",
        "replace did not take its own entry's place"
    );
}

fn history_state_survives_document_replacement<E: ScriptEngine>() {
    let journal = Journal::default();
    let mut runtime = runtime::<E>(&journal);
    let first_realm = runtime.top_realm();
    runtime.eval(r#"
        var shared = { n: 7 };
        var state = { first: shared, second: shared, map: new Map(),
                      date: new Date(1700000000000), big: BigInt(23) };
        state.self = state;
        state.map.set(shared, state);
        history.pushState(state, '', 'https://top.test/one.html');
        location.href = 'https://top.test/two.html';
    "#).expect("push and navigate");
    runtime.run_event_loop(100).expect("second document");
    assert_ne!(runtime.top_realm(), first_realm);
    assert_eq!(read(&mut runtime, "window.__page"), "two");

    runtime.eval("history.back();").expect("history back");
    runtime.run_event_loop(100).expect("traversed document");
    let restored_realm = runtime.top_realm();
    assert_eq!(read(&mut runtime, "window.__page"), "one");
    assert_eq!(read(&mut runtime, "location.href"), "https://top.test/one.html");
    assert_eq!(read(&mut runtime, "String(history.length)"), "3");
    assert_eq!(read(&mut runtime, r#"
        (function() {
          var a = history.state, b = history.state;
          return a !== b && a.self === a && a.first === a.second &&
            a.map.get(a.first) === a && a.first.n === 7 &&
            a.date.getTime() === 1700000000000 && a.big === BigInt(23) &&
            Object.getPrototypeOf(a) === Object.prototype &&
            Object.getPrototypeOf(a.map) === Map.prototype &&
            Object.getPrototypeOf(a.date) === Date.prototype;
        })()
    "#), "true");

    runtime.eval("history.back();").expect("same-document back");
    runtime.run_event_loop(20).expect("same-document tasks");
    assert_eq!(runtime.top_realm(), restored_realm);
    assert_eq!(read(&mut runtime, "history.state === null"), "true");
    runtime.eval("history.forward();").expect("same-document forward");
    runtime.run_event_loop(20).expect("same-document tasks");
    assert_eq!(runtime.top_realm(), restored_realm);
    assert_eq!(read(&mut runtime, "history.state.first.n"), "7");
}

fn queued_history_target_is_cancelled_after_a_write<E: ScriptEngine>() {
    let reply = Rc::new(Cell::new(HistoryReply::Normal));
    let mut runtime = history_runtime::<E>(&reply);
    let realm = runtime.top_realm();
    runtime.eval(r#"
        history.back();
        history.pushState({ page: 'new' }, '', 'https://top.test/new');
    "#).expect("queue then mutate history");
    runtime.run_event_loop(100).expect("queued traversal task");
    assert_eq!(runtime.top_realm(), realm, "stale target replaced B");
    assert_eq!(read(&mut runtime, "window.__page"), "two");
    assert_eq!(read(&mut runtime, "location.href"), "https://top.test/new");
    assert_eq!(read(&mut runtime, "history.state.page"), "new");
    assert_eq!(read(&mut runtime, "String(history.length)"), "4");
    runtime.eval("history.back();").expect("back to B entry");
    runtime.run_event_loop(20).expect("same-document traversal");
    assert_eq!(runtime.top_realm(), realm);
    assert_eq!(read(&mut runtime, "history.state.page"), "B");
    assert_eq!(read(&mut runtime, "location.href"), "https://top.test/two.html");
}

fn unload_history_write_cancels_queued_target<E: ScriptEngine>() {
    let reply = Rc::new(Cell::new(HistoryReply::Normal));
    let mut runtime = history_runtime::<E>(&reply);
    let realm = runtime.top_realm();
    runtime.eval(r#"
        window.addEventListener('unload', function() {
          window.__unloadSeen = true;
          history.pushState({ page: 'unload' }, '', 'https://top.test/during-unload');
        });
        history.back();
    "#).expect("queue traversal with unload write");
    runtime.run_event_loop(100).expect("unload callback and traversal task");
    assert_eq!(runtime.top_realm(), realm, "unload write did not cancel target");
    assert_eq!(read(&mut runtime, "window.__page"), "two");
    assert_eq!(read(&mut runtime, "window.__unloadSeen === true"), "true");
    assert_eq!(read(&mut runtime, "history.state.page"), "unload");
    assert_eq!(read(&mut runtime, "location.href"), "https://top.test/during-unload");
    assert_eq!(read(&mut runtime, "String(history.length)"), "4");
    runtime.eval("history.back();").expect("back to B after unload write");
    runtime.run_event_loop(20).expect("same-document task");
    assert_eq!(runtime.top_realm(), realm);
    assert_eq!(read(&mut runtime, "history.state.page"), "B");
}

fn refused_history_target_keeps_source<E: ScriptEngine>() {
    let reply = Rc::new(Cell::new(HistoryReply::Normal));
    let mut runtime = history_runtime::<E>(&reply);
    let realm = runtime.top_realm();
    runtime.set_top_level_navigation_policy(|url| !url.starts_with("https://top.test/one.html"));
    runtime.eval("history.back();").expect("refused back");
    assert_eq!(read(&mut runtime, "history.state.page"), "B");
    runtime.run_event_loop(20).expect("refused tasks");
    assert_eq!(runtime.top_realm(), realm);
    assert_eq!(read(&mut runtime, "location.href"), "https://top.test/two.html");
    assert_eq!(read(&mut runtime, "history.state.page"), "B");
    runtime.eval("history.forward();").expect("forward stays out of range");
    assert_eq!(read(&mut runtime, "history.state.page"), "B");
}

fn failed_history_target_keeps_source<E: ScriptEngine>() {
    let reply = Rc::new(Cell::new(HistoryReply::Normal));
    let mut runtime = history_runtime::<E>(&reply);
    let realm = runtime.top_realm();
    for failed in [HistoryReply::NetworkError, HistoryReply::NoContent, HistoryReply::ResetContent] {
        reply.set(failed);
        runtime.eval("history.back();").expect("back request");
        assert_eq!(read(&mut runtime, "history.state.page"), "B");
        runtime.run_event_loop(100).expect("failed navigation task");
        assert_eq!(runtime.top_realm(), realm);
        assert_eq!(read(&mut runtime, "window.__page"), "two");
        assert_eq!(read(&mut runtime, "location.href"), "https://top.test/two.html");
        assert_eq!(read(&mut runtime, "history.state.page"), "B");
    }
}

fn redirected_history_target_keeps_state_and_final_url<E: ScriptEngine>() {
    let reply = Rc::new(Cell::new(HistoryReply::Normal));
    let mut runtime = history_runtime::<E>(&reply);
    reply.set(HistoryReply::Redirect);
    runtime.eval("history.back();").expect("redirected back");
    runtime.run_event_loop(100).expect("redirected traversal");
    let landed_realm = runtime.top_realm();
    assert_eq!(read(&mut runtime, "window.__page"), "final");
    assert_eq!(read(&mut runtime, "location.href"), "https://top.test/final.html#saved");
    assert_eq!(read(&mut runtime, "history.state.page"), "A");
    assert_eq!(read(&mut runtime, "String(history.length)"), "3");
    runtime.eval("history.go(0);").expect("revisit landed entry");
    runtime.run_event_loop(20).expect("same-document tasks");
    assert_eq!(runtime.top_realm(), landed_realm);
    assert_eq!(read(&mut runtime, "location.href"), "https://top.test/final.html#saved");
    assert_eq!(read(&mut runtime, "history.state.page"), "A");
}

fn a_base_less_top_document_still_resolves_a_fragment<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.parse_document_interleaved("<body><p>bare</p></body>", &NoScriptLoader);
    runtime.run_event_loop(20).expect("first load");
    let realm = runtime.top_realm();
    assert_eq!(read(&mut runtime, "location.href"), "about:blank");

    runtime
        .eval(
            "globalThis.__hash = 0;             window.addEventListener('hashchange', function(){ __hash++; });             location.assign('#x');",
        )
        .expect("fragment assign");
    runtime.run_event_loop(20).expect("tasks");

    assert_eq!(
        runtime.top_realm(),
        realm,
        "a base-less fragment navigation replaced the realm"
    );
    assert_eq!(read(&mut runtime, "location.href"), "about:blank#x");
    assert_eq!(read(&mut runtime, "location.hash"), "#x");
    assert_eq!(read(&mut runtime, "__hash"), "1");
    assert_eq!(
        read(&mut runtime, "document.querySelector('p').textContent"),
        "bare"
    );
}

fn a_context_less_location_navigates_nothing<E: ScriptEngine>() {
    let journal = Journal::default();
    let mut runtime = runtime::<E>(&journal);
    journal.clear();
    let top = runtime.top_realm();

    runtime
        .eval(
            "var f = document.createElement('iframe');             document.body.appendChild(f);             globalThis.__win = f.contentWindow;             globalThis.__loc = __win.location;             f.remove();",
        )
        .expect("removed frame");
    runtime.run_event_loop(50).expect("teardown");
    assert_eq!(
        read(&mut runtime, "__win.closed"),
        "true",
        "the removed frame's context is not reported discarded"
    );

    for call in [
        "__loc.assign('about:blank')",
        "__loc.replace('about:blank')",
        "__loc.assign('https://top.test/two.html')",
        "__loc.href = 'https://top.test/two.html'",
    ] {
        runtime.eval(call).unwrap_or_else(|_| panic!("{call}"));
        runtime.run_event_loop(50).expect("tasks");
        assert_eq!(
            runtime.top_realm(),
            top,
            "{call} navigated the top-level context"
        );
        assert_eq!(read(&mut runtime, "window.__page"), "one");
        assert_eq!(journal.read(), "", "{call} unloaded the top document");
    }
}

fn an_unparseable_top_level_url_is_abandoned<E: ScriptEngine>() {
    let journal = Journal::default();
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.set_script_resource_loader(Box::new(Pages));
    runtime.set_fetch_handler(Box::new(journal.clone()));
    runtime.parse_document_interleaved(&Pages::page("one"), &NoScriptLoader);
    runtime.run_event_loop(50).expect("first load");
    journal.clear();
    let realm = runtime.top_realm();
    assert_eq!(read(&mut runtime, "location.href"), "about:blank");

    for input in ["http://:", "relative.html", "not a url"] {
        runtime
            .eval(&format!("location.assign({input:?});"))
            .unwrap_or_else(|_| panic!("{input}"));
        runtime.run_event_loop(50).expect("tasks");
        assert_eq!(runtime.top_realm(), realm, "{input} replaced the realm");
        assert_eq!(read(&mut runtime, "location.href"), "about:blank");
        assert_eq!(read(&mut runtime, "window.__page"), "one");
        assert_eq!(journal.read(), "", "{input} unloaded the document");
    }

    runtime
        .eval("location.assign('https://top.test/two.html');")
        .expect("parseable");
    runtime.run_event_loop(100).expect("tasks");
    assert_ne!(runtime.top_realm(), realm);
    assert_eq!(read(&mut runtime, "window.__page"), "two");
}

macro_rules! backend {
    ($name:ident, $engine:ty) => {
        mod $name {
            #[test]
            fn navigates_three_times() {
                super::the_top_level_navigates_three_times::<$engine>();
            }
            #[test]
            fn policy_hook_refuses() {
                super::the_policy_hook_can_refuse::<$engine>();
            }
            #[test]
            fn fragment_keeps_the_document() {
                super::a_top_level_fragment_keeps_the_document::<$engine>();
            }
            #[test]
            fn history_joins_and_traverses() {
                super::top_level_history_joins_and_traverses::<$engine>();
            }
            #[test]
            fn structured_history_survives_document_replacement() {
                super::history_state_survives_document_replacement::<$engine>();
            }
            #[test]
            fn queued_history_target_cancelled_after_write() {
                super::queued_history_target_is_cancelled_after_a_write::<$engine>();
            }
            #[test]
            fn unload_history_write_cancels_queued_target() {
                super::unload_history_write_cancels_queued_target::<$engine>();
            }
            #[test]
            fn refused_history_target_keeps_source() {
                super::refused_history_target_keeps_source::<$engine>();
            }
            #[test]
            fn failed_history_target_keeps_source() {
                super::failed_history_target_keeps_source::<$engine>();
            }
            #[test]
            fn redirected_history_target_keeps_state_and_final_url() {
                super::redirected_history_target_keeps_state_and_final_url::<$engine>();
            }
            #[test]
            fn base_less_fragment_resolves() {
                super::a_base_less_top_document_still_resolves_a_fragment::<$engine>();
            }
            #[test]
            fn context_less_location_navigates_nothing() {
                super::a_context_less_location_navigates_nothing::<$engine>();
            }
            #[test]
            fn unparseable_top_level_url_abandoned() {
                super::an_unparseable_top_level_url_is_abandoned::<$engine>();
            }
        }
    };
}
backend!(boa, script_engine_boa::BoaEngine);
#[cfg(target_pointer_width = "64")]
backend!(nova, script_engine_nova::NovaEngine);
