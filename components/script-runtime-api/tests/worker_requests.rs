use std::time::Duration;

use script_engine_api::ScriptEngine;

#[path = "support/network.rs"]
#[allow(dead_code)]
mod network;
#[path = "support/workers.rs"]
mod workers;

use network::{File, Network, read};
use workers::{allow, answers, ask, details, page, quiet, until};

fn text(body: &str) -> File {
    File::new("text/plain", body)
}

fn requests_do_not_stop_a_worker<E: ScriptEngine>() {
    let net = Network::new(&[(
        "w.js",
        "onmessage = function(event) { postMessage(event.data); };
         fetch('slow.txt').then(function(answer) { return answer.text(); }).then(postMessage);
         var request = new XMLHttpRequest();
         request.onload = function() { postMessage('xhr ' + request.responseText); };
         request.open('GET', 'slow.xml');
         request.send();
         setTimeout(function() { postMessage('timer'); }, 1);",
    )]);
    net.serve("slow.txt", text("slow"));
    net.serve("slow.xml", text("slower"));
    let mut rt = page::<E>(&net);
    rt.eval("var worker = start('w.js');").expect("start");
    ask(&net, &mut rt, "w.js");
    net.answers_later.set(true);
    assert_eq!(answers(&mut rt, 1), "timer");
    rt.eval("worker.postMessage('hello');").expect("post");
    assert_eq!(answers(&mut rt, 1), "hello");
    for (url, expected) in [("slow.xml", "xhr slower"), ("slow.txt", "slow")] {
        ask(&net, &mut rt, url);
        net.answer(&mut rt, url);
        assert_eq!(answers(&mut rt, 1), expected);
    }
    assert_eq!(
        details(&net, "slow.txt"),
        "cors same-origin  https://page.test/dir/w.js https://page.test"
    );
}

fn an_aborted_request_is_cancelled_in_the_page<E: ScriptEngine>() {
    let net = Network::new(&[(
        "w.js",
        "var control = new AbortController();
         onmessage = function() { control.abort(); };
         fetch('slow.txt', { signal: control.signal })
           .catch(function(error) { postMessage(error.name); });",
    )]);
    let mut rt = page::<E>(&net);
    rt.eval("var worker = start('w.js');").expect("start");
    ask(&net, &mut rt, "w.js");
    net.answers_later.set(true);
    ask(&net, &mut rt, "slow.txt");
    rt.eval("worker.postMessage('stop');").expect("post");
    assert_eq!(answers(&mut rt, 1), "AbortError");
    let id = net.id("slow.txt");
    until(&mut rt, |_| *net.cancelled.borrow() == [id]);
}

fn a_stopped_worker_drops_its_requests<E: ScriptEngine>() {
    for stop in ["worker.terminate();", "worker.postMessage('close');"] {
        let net = Network::new(&[(
            "w.js",
            "onmessage = function() { close(); };
             fetch('slow.txt'); fetch('slower.txt');",
        )]);
        let mut rt = page::<E>(&net);
        rt.eval("var worker = start('w.js');").expect("start");
        ask(&net, &mut rt, "w.js");
        net.answers_later.set(true);
        ask(&net, &mut rt, "slow.txt");
        ask(&net, &mut rt, "slower.txt");
        rt.eval(stop).expect(stop);
        let ids = [net.id("slow.txt"), net.id("slower.txt")];
        until(&mut rt, |_| *net.cancelled.borrow() == ids);
        net.answer(&mut rt, "slow.txt");
        assert_eq!(quiet(&mut rt), "", "{stop}");
    }
}

fn messages_wait_for_the_script<E: ScriptEngine>() {
    for options in ["{}", "{ type: 'module' }"] {
        let net = Network::new(&[(
            "w.js",
            "Promise.resolve().then(function() { postMessage('started'); });
             onmessage = function(event) { postMessage('got ' + event.data); };",
        )]);
        net.answers_later.set(true);
        let mut rt = page::<E>(&net);
        rt.eval(&format!(
            "var worker = start('w.js', {options}); worker.postMessage('early');"
        ))
        .expect("start");
        ask(&net, &mut rt, "w.js");
        assert_eq!(quiet(&mut rt), "", "{options}");
        net.answer(&mut rt, "w.js");
        assert_eq!(answers(&mut rt, 2), "started | got early", "{options}");
    }
}

fn a_blob_worker_outlives_its_address<E: ScriptEngine>() {
    for (options, refusal) in [("{}", "SyntaxError"), ("{ type: 'module' }", "TypeError")] {
        let mut rt = page::<E>(&Network::new(&[]));
        rt.eval(&format!(
            "var script = \"postMessage(location.protocol + self.origin);\" +
               \"try {{ importScripts('/b.js'); }} catch (e) {{ postMessage(e.name); }}\";
             var url = URL.createObjectURL(new Blob([script], {{ type: 'text/javascript' }}));
             start(url, {options});
             URL.revokeObjectURL(url);"
        ))
        .expect("start");
        assert_eq!(
            answers(&mut rt, 2),
            format!("blob:https://page.test | {refusal}"),
            "{options}"
        );
    }
}

fn local_workers_keep_the_policy_of_their_page<E: ScriptEngine>() {
    let script = "fetch('https://page.test/data').then(function() { postMessage('ran'); });";
    let net = Network::new(&[("w.js", script)]);
    net.serve(
        "own.js",
        File::script(script).header("Referrer-Policy", "origin"),
    );
    net.serve("/data", text(""));
    let mut rt = net.open::<E>("<meta name=referrer content=no-referrer>");
    allow(&mut rt, Duration::from_secs(60));
    rt.eval(&format!("var script = {script:?};"))
        .expect("script");
    for (url, policy) in [
        ("URL.createObjectURL(new Blob([script]))", "no-referrer"),
        (
            "'data:text/javascript,' + encodeURIComponent(script)",
            "no-referrer",
        ),
        ("'own.js'", "origin"),
        ("'w.js'", ""),
    ] {
        net.requests.borrow_mut().clear();
        rt.eval(&format!("start({url});")).expect(url);
        assert_eq!(answers(&mut rt, 1), "ran", "{url}");
        assert_eq!(net.request("/data").referrer_policy, policy, "{url}");
    }
}

fn a_synchronous_request_gives_up_in_time<E: ScriptEngine>() {
    let net = Network::new(&[(
        "w.js",
        "onmessage = function() { postMessage('still here'); };
         try { importScripts('slow.js'); } catch (e) { postMessage(e.name); }",
    )]);
    let mut rt = net.page::<E>();
    allow(&mut rt, Duration::from_millis(200));
    rt.eval("start('w.js').postMessage(1);").expect("start");
    ask(&net, &mut rt, "w.js");
    net.answers_later.set(true);
    assert_eq!(answers(&mut rt, 2), "NetworkError | still here");
    assert_eq!(*net.cancelled.borrow(), [net.id("slow.js")]);
}

fn workers_start_workers<E: ScriptEngine>() {
    let net = Network::new(&[
        (
            "outer.js",
            "var inner = new Worker('lib/inner.js', { type: 'module' });
             inner.onmessage = function(event) { postMessage('outer ' + event.data); };
             inner.onerror = function(event) { postMessage('error ' + event.message); };",
        ),
        (
            "lib/inner.js",
            "import { name } from './a.js'; postMessage(name);",
        ),
        ("lib/a.js", "export const name = 'a';"),
    ]);
    let mut rt = page::<E>(&net);
    rt.eval("start('outer.js');").expect("start");
    assert_eq!(answers(&mut rt, 1), "outer a");
    assert_eq!(
        details(&net, "lib/inner.js"),
        "same-origin same-origin worker https://page.test/dir/outer.js https://page.test"
    );
}

fn worker_requests_wait_for_a_free_connection<E: ScriptEngine>() {
    let net = Network::new(&[(
        "w.js",
        "['1', '2', '3'].forEach(function(name) {
           fetch(name).then(function() { postMessage(name); });
         });",
    )]);
    for name in ["1", "2", "3"] {
        net.serve(name, text(name));
    }
    net.room.set(2);
    let mut rt = page::<E>(&net);
    rt.eval("start('w.js');").expect("start");
    assert_eq!(answers(&mut rt, 1), "1");
    assert_eq!(quiet(&mut rt), "");
    assert_eq!(net.requested(), ["w.js", "1"]);
    net.room.set(10);
    assert_eq!(answers(&mut rt, 2), "2 | 3");
    assert_eq!(read(&mut rt, "log.length"), "0");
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
    requests_do_not_stop_a_worker,
    an_aborted_request_is_cancelled_in_the_page,
    a_stopped_worker_drops_its_requests,
    messages_wait_for_the_script,
    a_blob_worker_outlives_its_address,
    local_workers_keep_the_policy_of_their_page,
    a_synchronous_request_gives_up_in_time,
    workers_start_workers,
    worker_requests_wait_for_a_free_connection,
);
