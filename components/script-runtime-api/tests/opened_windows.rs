use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime, WindowAnswer};
use std::{cell::RefCell, rc::Rc};

fn runtime<E: ScriptEngine>() -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://parent.example.org/path/a")
        .unwrap();
    rt.parse_document_interleaved("<!doctype html><body>", &NoScriptLoader);
    rt
}

fn check<E: ScriptEngine>(rt: &mut Runtime<E>, code: &str) {
    let v = rt.eval(code).unwrap();
    assert_eq!(rt.value_to_string(&v).unwrap(), "true", "{code}");
}

fn targets<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    check(
        &mut rt,
        r#"
        var f = document.createElement('iframe');
        f.name = 'inside';
        document.body.appendChild(f);
        open() === null && open('', '_SeLf') === window &&
        open('', '_top', 'noopener') === window && open('', '_parent') === window &&
        f.contentWindow.name === 'inside' && open('', 'inside') === f.contentWindow
    "#,
    );
    check(
        &mut rt,
        r#"
        f.contentWindow.name = 'changed';
        open('', 'inside') === null && open('', 'changed') === f.contentWindow
    "#,
    );
    check(
        &mut rt,
        r#"
        var error;
        try { open('http://['); } catch (e) { error = e.name; }
        error === 'SyntaxError'
    "#,
    );
}

fn request<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    let requests = Rc::new(RefCell::new(vec![]));
    let log = requests.clone();
    rt.set_window_policy(move |request| {
        log.borrow_mut().push(request.clone());
        WindowAnswer::HandOver
    });
    check(
        &mut rt,
        r#"
        open('../next', 'report', 'width=200, screenX = -9, noreferrer, popup=1') === null &&
        open('', '_self') === window && open('', '', 'noopener=0') === null
    "#,
    );
    let requests = requests.borrow();
    assert_eq!(requests.len(), 2);
    let first = &requests[0];
    assert_eq!(first.address, "https://parent.example.org/next");
    assert_eq!(first.name, "report");
    assert_eq!(first.place.width, Some(200));
    assert_eq!(first.place.left, Some(-9));
    assert!(first.is_popup && !first.has_activation && !first.has_opener);
    assert_eq!(first.asker.referrer_policy, "no-referrer");
    assert!(requests[1].has_opener && !requests[1].is_popup);
}

fn lifetime<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_window_policy(|_| WindowAnswer::Open);
    check(
        &mut rt,
        r#"
        sessionStorage.item = 'from opener';
        var c = open('', 'child', 'popup');
        c !== null && c !== window && c.parent === c && c.top === c &&
        c.opener === window && c.frameElement === null && c.document !== document &&
        c.name === 'child' && c.closed === false && length === 0 &&
        c.sessionStorage.item === 'from opener' && !c.menubar.visible &&
        open('', 'child') === c
    "#,
    );
    check(
        &mut rt,
        r#"
        c.sessionStorage.item = 'private';
        c.name = 'renamed';
        var reply;
        onmessage = e => reply = e.source === c && e.data === 'received';
        c.eval("onmessage = e => { if (e.source === opener) opener.postMessage('received','*'); };");
        c.postMessage('hello','*');
        sessionStorage.item === 'from opener' && open('', 'renamed') === c &&
        open('', 'renamed', 'noopener') === null
    "#,
    );
    rt.run_event_loop(100).unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "reply === true");
    check(
        &mut rt,
        "c.close(); c.closed && !closed && open('', 'renamed') !== c",
    );
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "c.closed && !closed");
}

macro_rules! engines {
    ($test:ident) => {
        mod $test {
            #[test]
            fn boa() {
                super::$test::<script_engine_boa::BoaEngine>();
            }
            #[test]
            #[cfg(target_pointer_width = "64")]
            fn nova() {
                super::$test::<script_engine_nova::NovaEngine>();
            }
        }
    };
}
engines!(targets);
engines!(request);
engines!(lifetime);

fn links_forms_and_activation<E: ScriptEngine>() {
    use layout_dom_api::LayoutDom;
    let mut rt = runtime::<E>();
    let requests = Rc::new(RefCell::new(vec![]));
    let log = requests.clone();
    rt.set_window_policy(move |request| {
        log.borrow_mut().push(request.clone());
        WindowAnswer::HandOver
    });
    rt.eval(r#"
        document.head.innerHTML = '<base target="_blank">';
        document.body.innerHTML = '<a href="/link">first</a><a href="/second" target="_blank" rel="opener">second</a><form target="pay" action="/send" rel="noreferrer"><input name="a" value="one"></form><button id="press">go</button>';
        document.links[0].click();
        document.links[1].click();
        document.forms[0].submit();
        document.getElementById('press').onclick = () => { open('/one'); open('/two'); };
    "#).unwrap();
    rt.run_event_loop(100).unwrap();
    let node = {
        let host = rt.host().borrow();
        host.dom
            .element_by_id(host.dom.document(), "press")
            .unwrap()
    };
    rt.dispatch_form_activation(node.raw(), None).unwrap();
    let log = requests.borrow();
    assert_eq!(log.len(), 5, "{log:?}");
    assert!(!log[0].has_opener && !log[0].has_activation);
    assert!(log[1].has_opener && !log[1].has_activation);
    assert_eq!(log[2].name, "pay");
    assert_eq!(log[2].address, "https://parent.example.org/send?a=one");
    assert!(!log[2].has_opener);
    assert_eq!(log[2].asker.referrer_policy, "no-referrer");
    assert!(log[3].has_activation && log[3].asker.user_activation);
    assert!(!log[4].has_activation && !log[4].asker.user_activation);
    check(
        &mut rt,
        "!navigator.userActivation.isActive && navigator.userActivation.hasBeenActive",
    );
}

fn sandbox<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_window_policy(|_| WindowAnswer::Open);
    check(
        &mut rt,
        r#"
        var f = document.createElement('iframe');
        f.setAttribute('sandbox', 'allow-scripts allow-same-origin');
        document.body.appendChild(f);
        f.contentWindow.eval('open() === null')
    "#,
    );
    check(
        &mut rt,
        r#"
        var a = open(), b = open();
        a.opener = null;
        a.opener === null && b.opener === window && a.top === a && b.top === b
    "#,
    );
    check(&mut rt, "close(); !closed");
    assert!(rt.take_window_close_request());
    assert!(!rt.take_window_close_request());
}
engines!(links_forms_and_activation);
engines!(sandbox);

struct Pages;
impl script_runtime_api::ScriptResourceLoader for Pages {
    fn load(&self, address: &str) -> Option<String> {
        match address {
            "https://other.test/continue" => Some(
                r#"<script>location.href = 'https://third.test/finish'</script>"#.into()),
            "https://third.test/finish" => Some(
                r#"<script>opener.postMessage('third','*');
                onmessage = () => location.replace('https://parent.example.org/return')</script>"#.into()),
            "https://other.test/first" => Some(
                r#"<title>one</title><script>name = 'first'; window.token = 42;
                onmessage = () => opener.postMessage(document.title, '*');</script>"#.into()),
            "https://other.test/second" => Some(
                r#"<script>const other = open('', 'first');
                if (other) other.document.title = 'shared';
                opener.postMessage(other ? other.token : 'missing', '*');</script>"#.into()),
            "https://other.test/move" => Some("<!doctype html><title>moved</title>".into()),
            "https://other.test/sign-in" => Some(
                r#"<!doctype html><body><script>
                onmessage = function(event) {
                    if (event.source === opener && event.origin === 'https://parent.example.org')
                        opener.postMessage({answer: event.data.value + 1}, event.origin);
                };
                opener.postMessage('ready', 'https://parent.example.org');
            </script>"#
                    .into(),
            ),
            "https://other.test/direct" => Some(
                r#"<!doctype html><script>
                let denied = [];
                for (let key of ['href', 'reload', 'host']) {
                    try { opener.location[key]; } catch (err) { denied.push(err.name); }
                }
                opener.postMessage(denied.join(','), '*');
                onmessage = () => { opener.location.replace('https://parent.example.org/return'); };
                opener.location = 'javascript:alert(1)';
                opener.location.href = '/relative';
                opener.location.replace('https://parent.example.org/return');
                </script>"#
                    .into(),
            ),
            "https://other.test/complete" => Some(
                r#"<!doctype html><body><iframe></iframe><script>
                onmessage = function(event) {
                    opener.postMessage('done:' + opener.length, event.origin);
                    close();
                };
                opener.postMessage('ready:' + opener.length, '*');
                </script>"#
                    .into(),
            ),
            "https://parent.example.org/return" => {
                Some("<!doctype html><title>back</title><body>done".into())
            },
            _ => None,
        }
    }
}

fn moving_host<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval("var child = open(); location.href = 'https://other.test/move'")
        .unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "location.hostname === 'parent.example.org' && !child.closed");
    rt.eval("child.close()").unwrap();
    rt.run_event_loop(100).unwrap();
    rt.eval("location.href = 'https://other.test/move'").unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "document.title === 'moved'");
}
engines!(moving_host);

fn different_sites<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    check(
        &mut rt,
        r#"
        var messages = [], child = open('https://other.test/sign-in', 'signIn');
        onmessage = e => {
            if (e.source === child && e.origin === 'https://other.test') messages.push(e.data);
        };
        child.opener === window && child.document.URL === 'about:blank'
    "#,
    );
    rt.run_event_loop(100).unwrap();
    assert_eq!(rt.remote_window_count(), 1);
    check(
        &mut rt,
        r#"
        var refused;
        try { child.document; } catch (e) { refused = e.name; }
        messages.join() === 'ready' && refused === 'SecurityError' &&
          !child.closed && child.opener === window && child.top === child
    "#,
    );
    rt.eval(
        r#"
        child.postMessage({value: 5}, 'https://wrong.test');
        child.postMessage({value: 41}, 'https://other.test');
    "#,
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "messages.length === 2 && messages[1].answer === 42",
    );
    rt.eval("child.location = 'https://parent.example.org/return'")
        .unwrap();
    rt.run_event_loop(100).unwrap();
    assert_eq!(rt.remote_window_count(), 0);
    check(
        &mut rt,
        "child.document.title === 'back' && child.opener === window && child.name === ''",
    );
    check(&mut rt, "child.close(); child.closed && !closed");
}
engines!(different_sites);

struct PolicyPages;
impl script_runtime_api::FetchHandler for PolicyPages {
    fn fetch_document(
        &self,
        request: script_runtime_api::FetchRequest,
    ) -> Option<script_runtime_api::DocumentAnswer> {
        let header = if request.url.contains("/trial") {
            "cross-origin-opener-policy-report-only"
        } else {
            "cross-origin-opener-policy"
        };
        let outcome = script_runtime_api::FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".into(),
            response_type: "basic".into(),
            url: request.url,
            redirected: false,
            headers: vec![(header.into(), "same-origin; report-to=\"policy\"".into())],
            body: "<!doctype html><title>served</title>".into(),
        };
        Some(script_runtime_api::DocumentAnswer {
            outcome,
            referrer: None,
        })
    }
}

fn opener_policy<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.set_fetch_handler(Box::new(PolicyPages));
    check(
        &mut rt,
        "var kept = open('/trial', 'trial'); kept.opener === window",
    );
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "kept.document.title === 'served' && !kept.closed && kept.opener === window",
    );
    check(
        &mut rt,
        "var severed = open('/enforce','severed'); !severed.closed",
    );
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "severed.closed && !closed && open('', 'severed') !== severed",
    );
}
engines!(opener_policy);

fn inherited_policy<E: ScriptEngine>() {
    use script_runtime_api::{OpenerReportBody, ReportDisposition};
    let mut rt = runtime::<E>();
    rt.set_document_response_headers(vec![(
        "cross-origin-opener-policy".into(),
        "same-origin; report-to=\"source\"".into(),
    )]);
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.set_fetch_handler(Box::new(PolicyPages));
    let reports = Rc::new(RefCell::new(Vec::new()));
    let log = reports.clone();
    rt.set_opener_report_handler(move |report| log.borrow_mut().push(report));
    check(
        &mut rt,
        "var child = open('/enforce', 'a'); child.opener === window",
    );
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "!child.closed && child.document.title === 'served' && child.opener === window",
    );
    assert!(reports.borrow().is_empty());
    check(
        &mut rt,
        "var trial = open('https://other.test/trial#private', 'b'); !trial.closed",
    );
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "trial.closed");
    let reports = reports.borrow();
    assert_eq!(reports.len(), 2, "{reports:?}");
    let away = reports.iter().find(|r| r.endpoint == "source").unwrap();
    assert_eq!(away.disposition, ReportDisposition::Enforce);
    assert!(matches!(
        away.body,
        OpenerReportBody::From {
            next_response_url: None
        }
    ));
    let incoming = reports.iter().find(|r| r.endpoint == "policy").unwrap();
    assert_eq!(incoming.disposition, ReportDisposition::Reporting);
    assert_eq!(incoming.url, "https://other.test/trial");
    assert!(matches!(
        incoming.body,
        OpenerReportBody::To {
            previous_response_url: None,
            ..
        }
    ));
}
engines!(inherited_policy);

fn reply_then_close<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval(
        r#"
        document.body.appendChild(document.createElement("iframe"));
        var answers = [], child = open("https://other.test/complete");
        onmessage = e => {
            if (e.source === child && e.origin === "https://other.test") answers.push(e.data);
        };
    "#,
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "answers.join() === 'ready:1' && child.length === 1",
    );
    rt.eval("document.querySelector('iframe').remove(); child.postMessage('finish', '*')")
        .unwrap();
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "answers.join() === 'ready:1,done:0' && child.closed && !closed",
    );
    assert_eq!(rt.remote_window_count(), 0);
}
engines!(reply_then_close);

fn delayed_close<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_window_policy(|_| WindowAnswer::Open);
    check(
        &mut rt,
        r#"
        var events = [], view = open('', 'pending');
        var sub = view.document.createElement('iframe');
        view.document.body.appendChild(sub);
        view.eval("onbeforeunload = () => opener.events.push('before'); onpagehide = () => opener.events.push('hide'); onunload = () => opener.events.push(opener.open() === null ? 'left' : 'opened')");
        view.close();
        view.close();
        view.closed && !view[0].closed && events.length === 0 && open('', 'pending') !== view
    "#,
    );
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "events.join() === 'before,hide,left' && view.closed && !closed",
    );
}
engines!(delayed_close);

fn opener_replacement<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    check(
        &mut rt,
        r#"
        var frame = document.body.appendChild(document.createElement('iframe'));
        var view = frame.contentWindow;
        var d = Object.getOwnPropertyDescriptor(view, 'opener'), read = d.get, write = d.set;
        view.opener = 7;
        var replaced = view.opener === 7 && read() === null;
        write('again');
        replaced && view.opener === 'again'
    "#,
    );
}
engines!(opener_replacement);

fn nearest_target<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_window_policy(|_| WindowAnswer::Open);
    check(
        &mut rt,
        r#"
        function append(parent, name) {
            var f = parent.document.createElement('iframe');
            f.name = name;
            parent.document.body.appendChild(f);
            return f.contentWindow;
        }
        var popup = open('', 'report'), distant = append(window, 'report');
        var branch = append(window, 'branch'), nearby = append(branch, 'report');
        var caller = append(branch, 'caller'), child = append(caller, 'report');
        var found = caller.open('', 'report') === child;
        child.name = 'other';
        found = found && caller.open('', 'report') === nearby;
        nearby.name = 'other';
        found = found && caller.open('', 'report') === distant;
        distant.name = 'other';
        found && caller.open('', 'report') === popup
    "#,
    );
}

engines!(nearest_target);

fn remote_location<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let seen = calls.clone();
    rt.set_top_level_navigation_policy(move |url| {
        seen.borrow_mut().push(url.to_owned());
        url == "https://other.test/direct"
    });
    rt.eval(
        "var denied; onmessage = e => { denied = e.data; }; var other = open('https://other.test/direct');",
    )
    .unwrap();
    rt.run_event_loop(100).unwrap();
    assert_eq!(
        *calls.borrow(),
        [
            "https://other.test/direct",
            "https://other.test/relative",
            "https://parent.example.org/return"
        ]
    );
    check(
        &mut rt,
        "denied === 'SecurityError,SecurityError,SecurityError' && location.pathname === '/path/a'",
    );
    rt.set_top_level_navigation_policy(|url| url == "https://parent.example.org/return");
    rt.eval("other.postMessage('continue', 'https://other.test')")
        .unwrap();
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "document.title === 'back' && location.pathname === '/return'",
    );
}

engines!(remote_location);

fn same_site_peers<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval("var replies = [], a = open('https://other.test/first'); onmessage=e=>replies.push([e.source===a,e.data].join(':'))").unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt,"open('', 'first') === a");
    rt.eval("var b = open('https://other.test/second')").unwrap();
    rt.run_event_loop(100).unwrap();
    let result = rt.eval("JSON.stringify(replies)").unwrap();
    assert_eq!(rt.remote_agent_count(),1);
    assert_eq!(rt.value_to_string(&result).unwrap(),r#"["false:42"]"#);
    rt.eval("b.close(); a.postMessage('read','*')").unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "b.closed && !a.closed && replies.join() === 'false:42,true:shared'");
}
engines!(same_site_peers);

fn separate_groups<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval("open('/return','_blank','noopener');open('https://other.test/move');open('https://other.test/move','_blank','noopener')").unwrap();
    rt.run_event_loop(200).unwrap();
    assert_eq!(rt.remote_window_count(), 3);
    assert_eq!(rt.remote_agent_count(), 3);
}
engines!(separate_groups);

#[path = "opened_windows/agents.rs"]
mod agents;

#[path = "opened_windows/reporting.rs"]
mod reporting;
