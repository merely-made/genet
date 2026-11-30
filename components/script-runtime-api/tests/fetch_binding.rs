// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `fetch()` host seam end-to-end through the JS surface, with a stub
//! handler (no real network). Proves: fetch() returns a Promise that resolves to
//! a Response carrying the handler's status/headers/body; the request reaches the
//! handler with method/url/headers/body intact; and no handler = a network error
//! (rejected promise). Backends: Boa (all targets) and Vano (64-bit targets).

use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, Runtime};

/// Echoes the request back: 200, a couple of headers describing the request, and
/// a body naming the method + url. Records the seen request for assertions.
struct EchoFetch;

impl FetchHandler for EchoFetch {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        let accept = req
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("accept"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".to_owned(),
            response_type: "basic".to_owned(),
            url: req.url.clone(),
            redirected: false,
            headers: vec![
                ("content-type".to_owned(), "text/plain".to_owned()),
                ("x-echo-method".to_owned(), req.method.clone()),
                ("x-echo-accept".to_owned(), accept),
                ("x-echo-body".to_owned(), req.body.is_some().to_string()),
            ],
            body: format!("echo:{}:{}", req.method, req.url).into_bytes(),
        }
    }
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, expr: &str) -> String {
    let v = rt.eval(expr).expect("eval");
    rt.engine_mut()
        .value_to_string(&v)
        .expect("value_to_string")
}

/// A deferred host: `start` records the id and returns `None` (leaving the Promise
/// pending); the test settles it later via `Runtime::settle_fetch` / `fail_fetch`,
/// and `cancel` records aborted ids. This is the actor-mailbox shape.
struct DeferredRecorder {
    seen: std::rc::Rc<std::cell::RefCell<Vec<(u64, String)>>>,
    cancelled: std::rc::Rc<std::cell::RefCell<Vec<u64>>>,
}

impl FetchHandler for DeferredRecorder {
    fn start(&self, id: u64, req: FetchRequest) -> Option<FetchOutcome> {
        self.seen.borrow_mut().push((id, req.url.clone()));
        None
    }
    fn cancel(&self, id: u64) {
        self.cancelled.borrow_mut().push(id);
    }
}

fn case_deferred_fetch_settles_later<E: ScriptEngine>() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(u64, String)>::new()));
    let cancelled = std::rc::Rc::new(std::cell::RefCell::new(Vec::<u64>::new()));
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_fetch_handler(Box::new(DeferredRecorder {
        seen: seen.clone(),
        cancelled: cancelled.clone(),
    }));

    // (1) A deferred fetch stays pending until the host settles it.
    rt.eval(r#"var D={}; fetch("http://x/a").then(function(r){D.s=r.status; return r.text();}).then(function(t){D.b=t;});"#).unwrap();
    rt.run_microtasks();
    assert_eq!(rt.pending_fetches(), 1, "deferred fetch is pending");
    assert_eq!(
        read(&mut rt, "String(D.s)"),
        "undefined",
        "not resolved before the host settles"
    );
    let id_a = seen.borrow()[0].0;
    rt.settle_fetch(
        id_a,
        FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".into(),
            response_type: "basic".into(),
            url: "http://x/a".into(),
            redirected: false,
            headers: vec![],
            body: b"hi".to_vec(),
        },
    ).unwrap();
    assert_eq!(read(&mut rt, "String(D.s)"), "200");
    assert_eq!(read(&mut rt, "D.b"), "hi");
    assert_eq!(
        rt.pending_fetches(),
        0,
        "settling removes the pending entry"
    );

    // (2) fail_fetch rejects with a TypeError (a network error).
    rt.eval(r#"var F={}; fetch("http://x/b").then(function(){F.r="ok";}, function(e){F.r=(e instanceof TypeError)?"TypeError":"other";});"#).unwrap();
    rt.run_microtasks();
    let id_b = seen.borrow()[1].0;
    rt.fail_fetch(id_b, "boom").unwrap();
    assert_eq!(read(&mut rt, "F.r"), "TypeError");

    // (3) Mid-flight abort cancels the in-flight request and rejects with AbortError.
    rt.eval(r#"var A={}; var c=new AbortController(); fetch("http://x/c",{signal:c.signal}).then(function(){A.r="ok";}, function(e){A.r=e.name;}); c.abort();"#).unwrap();
    rt.run_microtasks();
    let id_c = seen.borrow()[2].0;
    assert_eq!(
        read(&mut rt, "A.r"),
        "AbortError",
        "abort rejects with the signal reason"
    );
    assert!(
        cancelled.borrow().contains(&id_c),
        "host cancel() ran for the aborted id"
    );
    assert_eq!(rt.pending_fetches(), 0, "abort removes the pending entry");
}

fn ok_meta(url: &str) -> FetchOutcome {
    FetchOutcome {
        network_error: false,
        status: 200,
        status_text: "OK".into(),
        response_type: "basic".into(),
        url: url.into(),
        redirected: false,
        headers: vec![],
        body: vec![],
    }
}

fn case_streaming_response_body_delivers_incrementally<E: ScriptEngine>() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(u64, String)>::new()));
    let cancelled = std::rc::Rc::new(std::cell::RefCell::new(Vec::<u64>::new()));
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_fetch_handler(Box::new(DeferredRecorder {
        seen: seen.clone(),
        cancelled,
    }));

    // (1) Incremental read via response.body.getReader(): each chunk surfaces as it
    // is pushed; the reader parks between chunks and ends on close.
    rt.eval(
        r#"
        var S = { chunks: [] };
        fetch("http://x/stream").then(function(r){
          S.status = r.status;
          var rd = r.body.getReader();
          function pump(){ return rd.read().then(function(res){ if (res.done) { S.done = true; return; } S.chunks.push(new TextDecoder().decode(res.value)); return pump(); }); }
          return pump();
        });
        "#,
    ).unwrap();
    rt.run_microtasks();
    let id = seen.borrow()[0].0;
    rt.start_stream(id, ok_meta("http://x/stream")).unwrap();
    assert_eq!(
        read(&mut rt, "String(S.status)"),
        "200",
        "early-settled with status before body"
    );
    assert_eq!(
        read(&mut rt, "String(S.chunks.length)"),
        "0",
        "no chunks before any push"
    );
    rt.push_chunk(id, b"foo").unwrap();
    assert_eq!(read(&mut rt, "S.chunks.join(',')"), "foo");
    rt.push_chunk(id, b"bar").unwrap();
    assert_eq!(read(&mut rt, "S.chunks.join(',')"), "foo,bar");
    assert_eq!(
        read(&mut rt, "String(S.done)"),
        "undefined",
        "not done until close"
    );
    rt.close_stream(id).unwrap();
    assert_eq!(read(&mut rt, "String(S.done)"), "true");
    assert_eq!(
        rt.pending_fetches(),
        0,
        "closing a stream removes the pending entry"
    );

    // (2) Async drain via text() on a streaming response (resolves a primitive once
    // all chunks have arrived).
    rt.eval(r#"var T={}; fetch("http://x/s2").then(function(r){ return r.text(); }).then(function(t){ T.text = t; });"#).unwrap();
    rt.run_microtasks();
    let id2 = seen.borrow()[1].0;
    rt.start_stream(id2, ok_meta("http://x/s2")).unwrap();
    rt.push_chunk(id2, b"hel").unwrap();
    rt.push_chunk(id2, b"lo").unwrap();
    rt.close_stream(id2).unwrap();
    assert_eq!(
        read(&mut rt, "T.text"),
        "hello",
        "text() awaits the whole streamed body"
    );
}

fn case_abort_of_live_cloned_body_rejects_both_reads<E: ScriptEngine>() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(u64, String)>::new()));
    let cancelled = std::rc::Rc::new(std::cell::RefCell::new(Vec::<u64>::new()));
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_fetch_handler(Box::new(DeferredRecorder {
        seen: seen.clone(),
        cancelled: cancelled.clone(),
    }));

    rt.eval(
        r#"
        var C = {}, controller = new AbortController(), reason = {};
        fetch("http://x/live", {signal: controller.signal}).then(original => {
            const reader = original.body.getReader();
            try { original.clone(); } catch (error) { C.locked = error instanceof TypeError; }
            reader.releaseLock();

            const copy = original.clone();
            original.text().then(
                () => C.original = false, error => C.original = (error === reason));
            copy.text().then(
                () => C.copy = false, error => C.copy = (error === reason));
        });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    let id = seen.borrow()[0].0;
    rt.start_stream(id, ok_meta("http://x/live")).unwrap();
    assert_eq!(read(&mut rt, "String(C.locked)"), "true");
    assert_eq!(rt.pending_fetches(), 1);

    rt.eval("controller.abort(reason)").unwrap();
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "String(C.original) + ':' + String(C.copy)"),
        "true:true"
    );
    assert_eq!(cancelled.borrow().as_slice(), &[id]);
    assert_eq!(rt.pending_fetches(), 0);
}

fn case_fetch_resolves_to_response_through_the_handler<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_fetch_handler(Box::new(EchoFetch));

    rt.eval(
        r#"
        var R = {};
        fetch("http://example.test/path", { headers: { Accept: "text/plain" } })
          .then(function(res) {
            R.status = res.status;
            R.ok = res.ok;
            R.type = res.type;
            R.url = res.url;
            R.ct = res.headers.get("content-type");
            R.method = res.headers.get("x-echo-method");
            R.accept = res.headers.get("x-echo-accept");
            R.hadBody = res.headers.get("x-echo-body");
            return res.text();
          })
          .then(function(body) { R.body = body; });
        "#,
    )
    .unwrap();
    rt.run_microtasks();

    assert_eq!(read(&mut rt, "String(R.status)"), "200");
    assert_eq!(read(&mut rt, "String(R.ok)"), "true");
    assert_eq!(read(&mut rt, "R.type"), "basic");
    assert_eq!(read(&mut rt, "R.url"), "http://example.test/path");
    assert_eq!(read(&mut rt, "R.ct"), "text/plain");
    assert_eq!(read(&mut rt, "R.method"), "GET");
    assert_eq!(
        read(&mut rt, "R.accept"),
        "text/plain",
        "request headers reach the handler"
    );
    assert_eq!(read(&mut rt, "R.hadBody"), "false", "GET has no body");
    assert_eq!(read(&mut rt, "R.body"), "echo:GET:http://example.test/path");
}

fn case_post_body_reaches_the_handler<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_fetch_handler(Box::new(EchoFetch));
    rt.eval(
        r#"
        var R = {};
        fetch("http://x/y", { method: "post", body: "hello" })
          .then(function(res) { R.method = res.headers.get("x-echo-method"); R.hadBody = res.headers.get("x-echo-body"); });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "R.method"), "POST");
    assert_eq!(read(&mut rt, "R.hadBody"), "true");
}

fn case_no_handler_is_a_network_error<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // No set_fetch_handler → every fetch is a network error (rejected promise).
    rt.eval(
        r#"
        var R = { rejected: false };
        fetch("http://x/y").then(function() { R.rejected = false; }, function(e) { R.rejected = (e instanceof TypeError); });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "String(R.rejected)"),
        "true",
        "no handler rejects with a TypeError"
    );
}

// ---- Fetch API object semantics (no network / handler needed) ----

fn case_headers_object_semantics<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // append combines; get joins with ", "; case-insensitive; iteration sorted.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){var h=new Headers();h.append("X-A","1");h.append("x-a","2");return h.get("X-A");})()"#
        ),
        "1, 2"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){var h=new Headers({"Content-Type":"text/plain"});return String(h.has("content-type"));})()"#
        ),
        "true"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){var h=new Headers({a:"1"});h.set("A","9");h["delete"]("z");return h.get("a");})()"#
        ),
        "9"
    );
    // sorted iteration of names.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){var h=new Headers();h.append("b","2");h.append("a","1");var ks=[];h.forEach(function(v,k){ks.push(k);});return ks.join(",");})()"#
        ),
        "a,b"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){var h=new Headers();h.append("set-cookie","x=1");h.append("set-cookie","y=2");return h.getSetCookie().join("|");})()"#
        ),
        "x=1|y=2"
    );
    // invalid header name throws TypeError.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){try{new Headers().append("a b","1");return "noThrow";}catch(e){return e instanceof TypeError ? "TypeError" : "other";}})()"#
        ),
        "TypeError"
    );
}

fn case_request_object_semantics<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    assert_eq!(read(&mut rt, r#"new Request("http://x/y").method"#), "GET");
    assert_eq!(
        read(
            &mut rt,
            r#"new Request("http://x/y", {method:"post"}).method"#
        ),
        "POST"
    );
    assert_eq!(
        read(&mut rt, r#"new Request("http://x/y").url"#),
        "http://x/y"
    );
    // GET + body throws.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){try{new Request("http://x",{method:"GET",body:"b"});return "noThrow";}catch(e){return e instanceof TypeError?"TypeError":"other";}})()"#
        ),
        "TypeError"
    );
    // clone copies; reading body works.
    assert_eq!(
        read(
            &mut rt,
            r#"new Request("http://x",{method:"POST",body:"hi"}).clone().method"#
        ),
        "POST"
    );
    // header init carried.
    assert_eq!(
        read(
            &mut rt,
            r#"new Request("http://x",{headers:{Accept:"text/html"}}).headers.get("accept")"#
        ),
        "text/html"
    );
}

fn case_response_object_semantics<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    assert_eq!(
        read(
            &mut rt,
            r#"new Response("hi",{status:201,statusText:"Created"}).status"#
        ),
        "201"
    );
    assert_eq!(read(&mut rt, r#"String(new Response("hi").ok)"#), "true");
    assert_eq!(
        read(&mut rt, r#"String(new Response(null,{status:404}).ok)"#),
        "false"
    );
    // out-of-range status throws RangeError.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){try{new Response(null,{status:99});return "noThrow";}catch(e){return e instanceof RangeError?"RangeError":"other";}})()"#
        ),
        "RangeError"
    );
    // statics.
    assert_eq!(read(&mut rt, r#"Response.error().type"#), "error");
    assert_eq!(read(&mut rt, r#"String(Response.error().status)"#), "0");
    assert_eq!(
        read(
            &mut rt,
            r#"String(Response.redirect("http://h/",301).status)"#
        ),
        "301"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"Response.redirect("http://h/",301).headers.get("location")"#
        ),
        "http://h/"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"Response.json({a:1}).headers.get("content-type")"#
        ),
        "application/json"
    );
}

fn case_body_is_single_use<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // text() then json() of the same body: second read rejects.
    rt.eval(
        r#"
        var B = {};
        var r = new Response('{"k":1}');
        r.text().then(function(t){ B.first = t; return r.json(); }).then(
          function(){ B.second = "resolved"; },
          function(e){ B.second = (e instanceof TypeError) ? "rejected" : "other"; }
        );
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "B.first"), r#"{"k":1}"#);
    assert_eq!(
        read(&mut rt, "B.second"),
        "rejected",
        "a consumed body cannot be re-read"
    );
    // json() parses.
    rt.eval(r#"var J={}; new Response('{"k":42}').json().then(function(o){J.k=o.k;});"#)
        .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "String(J.k)"), "42");
}

fn case_url_object_semantics<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // Components.
    rt.eval(r#"var u = new URL("http://example.com:8080/a/b?x=1#h");"#)
        .unwrap();
    assert_eq!(read(&mut rt, "u.protocol"), "http:");
    assert_eq!(read(&mut rt, "u.hostname"), "example.com");
    assert_eq!(read(&mut rt, "u.port"), "8080");
    assert_eq!(read(&mut rt, "u.pathname"), "/a/b");
    assert_eq!(read(&mut rt, "u.search"), "?x=1");
    assert_eq!(read(&mut rt, "u.hash"), "#h");
    assert_eq!(read(&mut rt, "u.origin"), "http://example.com:8080");
    // Relative resolution against a base.
    assert_eq!(
        read(&mut rt, r#"new URL("c", "http://h/a/b").href"#),
        "http://h/a/c"
    );
    // An invalid URL throws; canParse reports it.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){try{new URL("not a url");return "no";}catch(e){return e instanceof TypeError?"TypeError":"other";}})()"#
        ),
        "TypeError"
    );
    assert_eq!(
        read(&mut rt, r#"String(URL.canParse("http://h/"))"#),
        "true"
    );
    assert_eq!(read(&mut rt, r#"String(URL.canParse("nope"))"#), "false");
    // A setter re-serializes through the url crate, and searchParams stays in sync.
    rt.eval(r#"var u2 = new URL("http://h/?a=1&b=2");"#)
        .unwrap();
    assert_eq!(read(&mut rt, r#"u2.searchParams.get("a")"#), "1");
    rt.eval(r#"u2.searchParams.set("a","9");"#).unwrap();
    assert_eq!(
        read(&mut rt, r#"String(u2.href.indexOf("a=9") >= 0)"#),
        "true"
    );
    rt.eval(r#"u2.hostname = "other";"#).unwrap();
    assert_eq!(read(&mut rt, "u2.host"), "other");
}

fn case_abort_controller_and_pre_aborted_fetch<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // No fetch handler installed: a pre-aborted signal must reject with the abort
    // reason *before* any network attempt (which would otherwise be a TypeError).
    rt.eval(
        r#"
        var A = {};
        var c = new AbortController();
        A.before = c.signal.aborted;
        var order = [], signal = c.signal;
        signal.addEventListener('abort', function(e) { A.event = e; order.push(e.isTrusted); });
        signal.onabort = function() { order.push('replaced'); };
        signal.addEventListener('abort', function() { order.push('last'); });
        signal.onabort = function(e) { order.push(e.currentTarget === signal && e === A.event); };
        c.abort();
        signal.onabort = null;
        signal.dispatchEvent(A.event);
        A.after = c.signal.aborted;
        fetch("http://x/", { signal: c.signal }).then(
          function(){ A.r = "resolved"; },
          function(e){ A.r = (e && e.name === "AbortError") ? "abort" : "other:" + (e && e.name); }
        );
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "String(A.before)"), "false");
    assert_eq!(read(&mut rt, "String(A.after)"), "true");
    assert_eq!(read(&mut rt, "order.join(',')"), "true,true,last,false,last");
    assert_eq!(read(&mut rt, "A.r"), "abort");
    // The custom abort reason propagates.
    rt.eval(
        r#"
        var R = {};
        var c2 = new AbortController();
        var reason = new Error("boom");
        c2.abort(reason);
        R.same = (c2.signal.reason === reason);
        fetch("http://x/", { signal: c2.signal }).then(function(){}, function(e){ R.rejected = (e === reason); });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "String(R.same)"), "true");
    assert_eq!(read(&mut rt, "String(R.rejected)"), "true");
    // No public constructor.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){try{new AbortSignal();return "no";}catch(e){return "threw";}})()"#
        ),
        "threw"
    );
}

fn case_web_globals_present<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // URLSearchParams.
    assert_eq!(
        read(&mut rt, r#"new URLSearchParams("a=1&b=2").get("b")"#),
        "2"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"new URLSearchParams([["a","1"],["a","2"]]).getAll("a").join(",")"#
        ),
        "1,2"
    );
    assert_eq!(
        read(&mut rt, r#"new URLSearchParams({x:"y"}).toString()"#),
        "x=y"
    );
    // TextEncoder / TextDecoder round-trip.
    assert_eq!(
        read(&mut rt, r#"String(new TextEncoder().encode("A")[0])"#),
        "65"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"new TextDecoder().decode(new TextEncoder().encode("héllo"))"#
        ),
        "héllo"
    );
    // Blob.
    assert_eq!(read(&mut rt, r#"String(new Blob(["hi","!"]).size)"#), "3");
    rt.eval(r#"var BL={}; new Blob(["hi"]).text().then(function(t){BL.t=t;});"#)
        .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "BL.t"), "hi");
    // FormData.
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){var f=new FormData();f.append("k","v");return f.get("k");})()"#
        ),
        "v"
    );
    // ReadableStream: read the single enqueued chunk, then done.
    rt.eval(
        r#"
        var S = {};
        var rs = new ReadableStream({ start: function(c){ c.enqueue(new TextEncoder().encode("yo")); c.close(); } });
        var rd = rs.getReader();
        rd.read().then(function(r){ S.first = new TextDecoder().decode(r.value); return rd.read(); }).then(function(r){ S.done = r.done; });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "S.first"), "yo");
    assert_eq!(read(&mut rt, "String(S.done)"), "true");
    // Response body as a stream.
    rt.eval(
        r#"
        var RB = {};
        var resp = new Response("body!");
        var reader = resp.body.getReader();
        reader.read().then(function(r){ RB.text = new TextDecoder().decode(r.value); });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "RB.text"), "body!");
}

/// Echoes the raw request body bytes back as the response body (and reports the
/// received byte length), so a test can prove bytes survive the round trip.
struct BinaryEcho;

impl FetchHandler for BinaryEcho {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        let body = req.body.unwrap_or_default();
        FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".to_owned(),
            response_type: "basic".to_owned(),
            url: req.url.clone(),
            redirected: false,
            headers: vec![("x-echo-len".to_owned(), body.len().to_string())],
            body,
        }
    }
}

fn case_binary_body_round_trips_losslessly<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_fetch_handler(Box::new(BinaryEcho));

    // A request body of every byte 0..256 (including NUL, 0x80, 0xFF) is echoed
    // back; the bytes must be identical end to end (JS -> binary string -> Rust
    // bytes -> handler -> binary string -> JS bytes).
    rt.eval(
        r#"
        var B = {};
        var src = new Uint8Array(256);
        for (var i = 0; i < 256; i++) src[i] = i;
        fetch("http://x/", { method: "POST", body: src })
          .then(function(res) { B.len = res.headers.get("x-echo-len"); return res.arrayBuffer(); })
          .then(function(buf) {
            var out = new Uint8Array(buf);
            B.outLen = out.length;
            var ok = (out.length === 256);
            for (var j = 0; j < 256 && ok; j++) if (out[j] !== j) ok = false;
            B.identical = ok;
          });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "B.len"),
        "256",
        "handler received all 256 bytes"
    );
    assert_eq!(read(&mut rt, "String(B.outLen)"), "256");
    assert_eq!(
        read(&mut rt, "String(B.identical)"),
        "true",
        "every byte survived the round trip"
    );
}

fn case_stream_backed_body_semantics<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // A stream already locked / disturbed is not a usable body (from-stream).
    assert_eq!(
        read(
            &mut rt,
            r#"(function(){var s=new ReadableStream();s.getReader();try{new Response(s);return "no";}catch(e){return e instanceof TypeError?"TypeError":"other";}})()"#
        ),
        "TypeError"
    );
    // A non-Uint8Array chunk makes consumption fail with a TypeError (bad-chunk).
    rt.eval(
        r#"
        var BC = {};
        var s = new ReadableStream({ start: function(c){ c.enqueue("not bytes"); c.close(); } });
        new Response(s).text().then(function(){ BC.r = "resolved"; }, function(e){ BC.r = e instanceof TypeError ? "TypeError" : "other"; });
        "#,
    ).unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "BC.r"), "TypeError");
    // After consuming, body is non-null but getReader() throws (disturbed-5).
    rt.eval(
        r#"
        var D = {};
        var s = new ReadableStream({ start: function(c){ c.enqueue(new TextEncoder().encode("hi")); c.close(); } });
        var resp = new Response(s);
        resp.text().then(function(t){
          D.text = t;
          D.bodyNotNull = (resp.body !== null);
          try { resp.body.getReader(); D.getReader = "ok"; } catch (e) { D.getReader = e instanceof TypeError ? "TypeError" : "other"; }
        });
        "#,
    ).unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "D.text"), "hi");
    assert_eq!(read(&mut rt, "String(D.bodyNotNull)"), "true");
    assert_eq!(read(&mut rt, "D.getReader"), "TypeError");
    // Reading the original stream disturbs the response's body (disturbed-6).
    rt.eval(
        r#"
        var U = {};
        var s = new ReadableStream();
        var resp = new Response(s);
        U.onConstruct = resp.bodyUsed;
        var rd = s.getReader();
        U.afterGetReader = resp.bodyUsed;
        rd.read();
        U.afterRead = resp.bodyUsed;
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "String(U.onConstruct)"), "false");
    assert_eq!(read(&mut rt, "String(U.afterGetReader)"), "false");
    assert_eq!(read(&mut rt, "String(U.afterRead)"), "true");
}

fn case_writable_stream_and_pipe<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    // pipeTo disturbs the source synchronously (the by-pipe tests).
    rt.eval(
        r#"
        var P = {};
        var r = new Response(new ReadableStream());
        r.body.pipeTo(new WritableStream({}));
        P.disturbed = r.bodyUsed;
        var ws = new WritableStream({}); ws.getWriter(); P.wlocked = ws.locked;
        var r2 = new Response(new ReadableStream());
        var out = r2.body.pipeThrough({ writable: new WritableStream({}), readable: new ReadableStream() });
        P.ptDisturbed = r2.bodyUsed;
        P.ptIsReadable = (out instanceof ReadableStream);
        "#,
    ).unwrap();
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "String(P.disturbed)"),
        "true",
        "pipeTo disturbs synchronously"
    );
    assert_eq!(read(&mut rt, "String(P.wlocked)"), "true");
    assert_eq!(
        read(&mut rt, "String(P.ptDisturbed)"),
        "true",
        "pipeThrough disturbs synchronously"
    );
    assert_eq!(
        read(&mut rt, "String(P.ptIsReadable)"),
        "true",
        "pipeThrough returns the readable"
    );
    // A WritableStream sink receives writes; a TransformStream relays chunks.
    rt.eval(
        r#"
        var W = {};
        var sink = new WritableStream({ write: function(chunk){ W.got = chunk; } });
        var w = sink.getWriter(); w.write("hello").then(function(){ W.done = true; });
        var T = {};
        var ts = new TransformStream();
        var tw = ts.writable.getWriter(); tw.write(new TextEncoder().encode("xfer")); tw.close();
        ts.readable.getReader().read().then(function(res){ T.first = new TextDecoder().decode(res.value); });
        "#,
    ).unwrap();
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "W.got"), "hello");
    assert_eq!(read(&mut rt, "String(W.done)"), "true");
    assert_eq!(
        read(&mut rt, "T.first"),
        "xfer",
        "TransformStream relays the chunk"
    );
}
macro_rules! both_engines {
    ($($case:ident => ($boa:ident, $vano:ident)),* $(,)?) => {
        $(
            #[test]
            fn $boa() { $case::<script_engine_boa::BoaEngine>(); }
            #[cfg(target_pointer_width = "64")]
            #[test]
            fn $vano() { $case::<script_engine_nova::NovaEngine>(); }
        )*
    };
}

both_engines! {
    case_deferred_fetch_settles_later => (deferred_fetch_settles_later, deferred_fetch_settles_later_vano),
    case_streaming_response_body_delivers_incrementally => (streaming_response_body_delivers_incrementally, streaming_response_body_delivers_incrementally_vano),
    case_abort_of_live_cloned_body_rejects_both_reads => (abort_of_live_cloned_body_rejects_both_reads, abort_of_live_cloned_body_rejects_both_reads_vano),
    case_fetch_resolves_to_response_through_the_handler => (fetch_resolves_to_response_through_the_handler, fetch_resolves_to_response_through_the_handler_vano),
    case_post_body_reaches_the_handler => (post_body_reaches_the_handler, post_body_reaches_the_handler_vano),
    case_no_handler_is_a_network_error => (no_handler_is_a_network_error, no_handler_is_a_network_error_vano),
    case_headers_object_semantics => (headers_object_semantics, headers_object_semantics_vano),
    case_request_object_semantics => (request_object_semantics, request_object_semantics_vano),
    case_response_object_semantics => (response_object_semantics, response_object_semantics_vano),
    case_body_is_single_use => (body_is_single_use, body_is_single_use_vano),
    case_url_object_semantics => (url_object_semantics, url_object_semantics_vano),
    case_abort_controller_and_pre_aborted_fetch => (abort_controller_and_pre_aborted_fetch, abort_controller_and_pre_aborted_fetch_vano),
    case_web_globals_present => (web_globals_present, web_globals_present_vano),
    case_binary_body_round_trips_losslessly => (binary_body_round_trips_losslessly, binary_body_round_trips_losslessly_vano),
    case_stream_backed_body_semantics => (stream_backed_body_semantics, stream_backed_body_semantics_vano),
    case_writable_stream_and_pipe => (writable_stream_and_pipe, writable_stream_and_pipe_vano),
}

#[cfg(test)]
mod phase_c_form_data_fixtures {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    #[derive(Clone, Default)]
    struct Capture(Rc<RefCell<Vec<FetchRequest>>>);
    impl FetchHandler for Capture {
        fn fetch(&self, request: FetchRequest) -> FetchOutcome {
            let outcome = FetchOutcome {
                network_error: false,
                status: 200,
                status_text: "OK".into(),
                response_type: "basic".into(),
                url: request.url.clone(),
                redirected: false,
                headers: request.headers.clone(),
                body: request.body.clone().unwrap_or_default(),
            };
            self.0.borrow_mut().push(request);
            outcome
        }
    }
    fn fixture<E: ScriptEngine>() -> (Runtime<E>, Capture) {
        let mut rt = Runtime::<E>::new().unwrap();
        rt.set_base_url("https://forms.test/source").unwrap();
        let capture = Capture::default();
        rt.set_fetch_handler(Box::new(capture.clone()));
        (rt, capture)
    }
    fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) {
        if let Err(error) = rt.eval(source) {
            panic!("{}\n{source}", rt.describe_error(&error));
        }
    }
    fn request<E: ScriptEngine>(rt: &mut Runtime<E>, capture: &Capture) -> FetchRequest {
        rt.run_microtasks();
        let requests = capture.0.borrow();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        FetchRequest {
            method: request.method.clone(),
            url: request.url.clone(),
            headers: request.headers.clone(),
            body: request.body.clone(),
            cache: request.cache.clone(),
            redirect: request.redirect.clone(),
            mode: request.mode.clone(),
            referrer: request.referrer.clone(),
            referrer_policy: request.referrer_policy.clone(),
            credentials: request.credentials.clone(),
            integrity: request.integrity.clone(),
            upgrade_insecure_requests: request.upgrade_insecure_requests,
            block_all_mixed_content: request.block_all_mixed_content,
        }
    }
    fn boundary(request: &FetchRequest) -> String {
        request
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .unwrap()
            .1
            .strip_prefix("multipart/form-data; boundary=")
            .expect("actual multipart Content-Type")
            .to_owned()
    }
    fn binary_payload<E: ScriptEngine>() {
        let (mut rt, capture) = fixture::<E>();
        run(
            &mut rt,
            r#"var fd=new FormData();fd.append('upload',new File([new Uint8Array([0,128,255])],'a.bin',{type:'application/octet-stream'}));fetch('/echo',{method:'POST',body:fd});"#,
        );
        let r = request(&mut rt, &capture);
        let b = boundary(&r);
        let mut expected=format!("--{b}\r\nContent-Disposition: form-data; name=\"upload\"; filename=\"a.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        expected.extend_from_slice(&[0, 128, 255]);
        expected.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
        assert_eq!(
            r.body.unwrap(),
            expected,
            "binary must not pass through UTF8 decode/encode"
        );
    }
    fn escaped_headers<E: ScriptEngine>() {
        let (mut rt, capture) = fixture::<E>();
        run(
            &mut rt,
            r#"var fd=new FormData();fd.append('n\r"',new File([new Uint8Array([0,128,255])],'f\r"\n\\.bin'));fd.append('text','a\nb');fetch('/echo',{method:'POST',body:fd});"#,
        );
        let r = request(&mut rt, &capture);
        let b = boundary(&r);
        let mut expected=format!("--{b}\r\nContent-Disposition: form-data; name=\"n%0D%0A%22\"; filename=\"f%0D%22%0A\\.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        expected.extend_from_slice(&[0, 128, 255]);
        expected.extend_from_slice(format!("\r\n--{b}\r\nContent-Disposition: form-data; name=\"text\"\r\n\r\na\r\nb\r\n--{b}--\r\n").as_bytes());
        assert_eq!(r.body.unwrap(), expected);
    }
    fn request_snapshot_private_fields<E: ScriptEngine>() {
        let (mut rt, capture) = fixture::<E>();
        run(
            &mut rt,
            r#"var original=new File([new Uint8Array([0,128,255])],'a.bin'),fd=new FormData();fd.append('upload',original);var req=new Request('https://forms.test/echo',{method:'POST',body:fd});fd.set('upload','late');original._b=new Uint8Array([9]);fd._l=[['fake','forged']];fetch(req.clone());"#,
        );
        let r = request(&mut rt, &capture);
        let b = boundary(&r);
        let mut expected=format!("--{b}\r\nContent-Disposition: form-data; name=\"upload\"; filename=\"a.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        expected.extend_from_slice(&[0, 128, 255]);
        expected.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
        assert_eq!(
            r.body.unwrap(),
            expected,
            "Request extraction snapshots FD and private bytes"
        );
    }
    fn response_formdata_binary<E: ScriptEngine>() {
        let (mut rt, _) = fixture::<E>();
        run(
            &mut rt,
            r#"var prefix='--B\r\nContent-Disposition: form-data; name="upload"; filename="a.bin"\r\nContent-Type: application/octet-stream\r\n\r\n';var suffix='\r\n--B--\r\n';var parts=[new TextEncoder().encode(prefix),new Uint8Array([0,128,255]),new TextEncoder().encode(suffix)];var all=new Uint8Array(parts[0].length+3+parts[2].length);all.set(parts[0]);all.set(parts[1],parts[0].length);all.set(parts[2],parts[0].length+3);globalThis.result='pending';new Response(all,{headers:{'content-type':'multipart/form-data; boundary=B'}}).formData().then(function(fd){return fd.get('upload').arrayBuffer();}).then(function(b){result=Array.from(new Uint8Array(b)).join(',');});"#,
        );
        rt.run_microtasks();
        assert_eq!(
            read(&mut rt, "result"),
            "0,128,255",
            "multipart parser must decode only text parts"
        );
    }
    fn blob_private_body<E: ScriptEngine>() {
        let (mut rt, capture) = fixture::<E>();
        run(
            &mut rt,
            r#"var original=new Blob([new Uint8Array([0,128,255])],{type:'application/test'});original._b=new Uint8Array([9]);Object.defineProperty(original,'type',{value:'shadow/type'});var saved=Blob;Blob=function(){throw new Error('public Blob constructor');};try{fetch('/echo',{method:'POST',body:original});}finally{Blob=saved;}"#,
        );
        let r = request(&mut rt, &capture);
        assert_eq!(r.body.as_deref(), Some(&[0, 128, 255][..]));
        assert_eq!(
            r.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                .map(|(_, v)| v.as_str()),
            Some("application/test")
        );
    }
    fn fake_body_union<E: ScriptEngine>() {
        let (mut rt, capture) = fixture::<E>();
        run(
            &mut rt,
            r#"var fake=Object.create(FormData.prototype);fake._l=[['forged','yes']];fake.toString=function(){return 'fake-plain';};fetch('/echo',{method:'POST',body:fake});"#,
        );
        let r = request(&mut rt, &capture);
        assert_eq!(
            r.body.as_deref(),
            Some(&b"fake-plain"[..]),
            "prototype fake is string BodyInit, not branded FD"
        );
    }
    fn private_wire_tojson<E: ScriptEngine>() {
        let (mut rt, capture) = fixture::<E>();
        run(
            &mut rt,
            r#"var fd=new FormData();fd.append('upload',new File([new Uint8Array([0,128,255])],'a.bin'));var calls=0,saved={o:Object.getOwnPropertyDescriptor(Object.prototype,'toJSON'),a:Object.getOwnPropertyDescriptor(Array.prototype,'toJSON')},caught=null;function poison(){calls++;throw new Error('private wire exposed');}try{Object.defineProperty(Object.prototype,'toJSON',{configurable:true,value:poison});Object.defineProperty(Array.prototype,'toJSON',{configurable:true,value:poison});fetch('/echo',{method:'POST',body:fd});}catch(e){caught=e;}finally{function restore(o,k,d){if(d)Object.defineProperty(o,k,d);else delete o[k];}restore(Object.prototype,'toJSON',saved.o);restore(Array.prototype,'toJSON',saved.a);}if(caught || calls!==0)throw new Error('manual private wire must bypass inherited toJSON');"#,
        );
        let r = request(&mut rt, &capture);
        assert!(r.body.unwrap().windows(3).any(|w| w == [0, 128, 255]));
    }
    fn xhr_fd_binary<E: ScriptEngine>() {
        let (mut rt, capture) = fixture::<E>();
        run(
            &mut rt,
            r#"var fd=new FormData();fd.append('upload',new File([new Uint8Array([0,128,255])],'a.bin'));var xhr=new XMLHttpRequest();xhr.open('POST','/echo',false);xhr.send(fd);"#,
        );
        let r = request(&mut rt, &capture);
        let b = boundary(&r);
        let mut expected=format!("--{b}\r\nContent-Disposition: form-data; name=\"upload\"; filename=\"a.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        expected.extend_from_slice(&[0, 128, 255]);
        expected.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
        assert_eq!(r.body.unwrap(), expected, "XHR shares exact binary FD body");
    }
    macro_rules! both{($($name:ident=>$case:ident),*$(,)?)=>{$(mod $name{#[test]fn boa(){super::$case::<script_engine_boa::BoaEngine>();}#[cfg(target_pointer_width="64")]#[test]fn nova(){super::$case::<script_engine_nova::NovaEngine>();}})*};}
    both! {
        phase_c_fetch_form_data_binary_payload=>binary_payload,
        phase_c_fetch_form_data_escaped_headers=>escaped_headers,
        phase_c_fetch_form_data_request_snapshot=>request_snapshot_private_fields,
        phase_c_fetch_form_data_response_binary=>response_formdata_binary,
        phase_c_fetch_form_data_blob_private_body=>blob_private_body,
        phase_c_fetch_form_data_fake_body_union=>fake_body_union,
        phase_c_fetch_form_data_private_wire_tojson=>private_wire_tojson,
        phase_c_fetch_form_data_xhr_binary=>xhr_fd_binary,
    }
}
