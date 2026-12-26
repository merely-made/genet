use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const HELPERS: &str = r#"
    function refused(call) { try { call(); } catch (error) { return error.name; } return 'done'; }
    function say() { console.log(Array.from(arguments, String).join('|')); }
"#;

fn page<E: ScriptEngine>(url: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><head></head><body><iframe></iframe></body></html>",
    ));
    rt.set_base_url(url).expect("address");
    rt.set_viewport_size(300.0, 200.0);
    rt.eval(HELPERS).expect("helpers");
    rt
}

fn said<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> Vec<String> {
    rt.host().borrow_mut().console.clear();
    rt.eval(source).expect("script");
    rt.run_microtasks();
    rt.host().borrow().console.clone()
}

fn the_navigator_introduces_the_engine<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    let lines = said(
        &mut rt,
        r#"
        var n = navigator, get = Object.getOwnPropertyDescriptor(Navigator.prototype, 'userAgent').get;
        say(n.userAgent, n.appCodeName, n.product, n.productSub, n.vendor === '', n.webdriver, n.cookieEnabled);
        say(Object.keys(n).length, n instanceof Navigator, refused(function() { new Navigator(); }),
          refused(function() { get.call({}); }), n.languages.join(), Object.isFrozen(n.languages),
          n.languages === n.languages, n.hardwareConcurrency > 0, n.plugins.length, n.mimeTypes.length,
          n.javaEnabled(), n.clientInformation, clientInformation === n);
        navigator = 5; say(navigator === n);
        say(refused(function() { n.registerProtocolHandler('tel', '/%s'); }),
          refused(function() { n.registerProtocolHandler('https', '/%s'); }),
          refused(function() { n.registerProtocolHandler('web+tea', '/x'); }),
          refused(function() { n.registerProtocolHandler('web+tea', 'https://other.test/%s'); }));
        n.permissions.query({ name: 'geolocation' }).then(function(status) { say(status.name, status.state); });
        n.permissions.query({ name: 'nothing' }).catch(function(error) { say(error.name); });
        "#,
    );
    let agent = genet_host_api::USER_AGENT;
    assert_eq!(lines[0], format!("{agent}|Mozilla|Gecko|20100101|true|false|true"));
    assert_eq!(
        lines[1..],
        [
            "0|true|TypeError|TypeError|en-US,en|true|true|true|0|0|false|undefined|true",
            "true",
            "done|SecurityError|SyntaxError|SecurityError",
            "geolocation|denied",
            "TypeError",
        ]
    );
}

fn window_members_can_be_replaced<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    let lines = said(
        &mut rt,
        r#"
        say(innerWidth, visualViewport.width, visualViewport.scale, screenX, toolbar.visible,
          toolbar === toolbar, toolbar === menubar, toolbar instanceof BarProp, String(external));
        innerWidth = 'mine'; screenX = 9; toolbar = 1;
        say(innerWidth, screenX, toolbar, visualViewport.width, 'innerWidth' in window);
        status = 5; say(typeof status, status, alert('x'), confirm('x'), prompt('x', 'y'));
        say(refused(function() { moveTo(1); }), refused(function() { moveTo(1, 2); }), screen.orientation.type);
        var frame = frames[0], bar = frame.toolbar;
        say(bar.visible, bar === toolbar, frame.closed);
        document.querySelector('iframe').remove();
        say(bar.visible, frame.closed);
        "#,
    );
    assert_eq!(
        lines,
        [
            "300|300|1|0|true|true|false|true|[object External]",
            "mine|9|1|300|true",
            "string|5|undefined|false|null",
            "TypeError|done|landscape-primary",
            "true|false|false",
            "false|true",
        ]
    );
}

fn the_history_has_an_interface<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    let lines = said(
        &mut rt,
        r#"
        say(history instanceof History, Object.keys(history).length, history.length, history.state,
          refused(function() { new History(); }), refused(function() { history.pushState(1); }),
          refused(function() { History.prototype.back.call({}); }));
        history.pushState({ a: 1 }, '', '/b');
        history.scrollRestoration = 'manual'; history.scrollRestoration = 'none';
        say(history.length, history.state.a, location.pathname, history.scrollRestoration, History.prototype.go.length);
        "#,
    );
    assert_eq!(
        lines,
        ["true|0|1|null|TypeError|TypeError|TypeError", "2|1|/b|manual|0"]
    );
}

fn errors_can_be_reported<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    let lines = said(
        &mut rt,
        r#"
        var seen = [];
        addEventListener('error', function(event) { seen.push(event.error, event.message !== ''); });
        var error = new RangeError('far');
        reportError(error); reportError(1); reportError(undefined);
        reportError({ get message() { throw new Error('read'); } });
        say(seen[0] === error, seen[1], seen[2], seen[3], seen[4], seen[5], seen.length, refused(function() { reportError(); }));
        "#,
    );
    assert_eq!(lines.last().unwrap(), "true|true|1|true|undefined|true|8|TypeError");
}

fn idle_callbacks_wait_for_a_quiet_moment<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    rt.eval(
        r#"
        var log = [];
        var dropped = requestIdleCallback(function() { log.push('dropped'); });
        requestIdleCallback(function(deadline) {
          var left = deadline.timeRemaining();
          log.push('first', deadline.didTimeout, left > 0 && left <= 50, deadline instanceof IdleDeadline);
          requestIdleCallback(function() { log.push('later'); });
        });
        requestIdleCallback(function() { log.push('second'); });
        cancelIdleCallback(dropped);
        setTimeout(function() { log.push('timer'); }, 0);
        "#,
    )
    .expect("script");
    rt.run_timers(1, 0.0).expect("timers");
    assert_eq!(said(&mut rt, "say(log.join(' '));"), ["timer"]);
    for now in 1..40 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        rt.run_timers(1, f64::from(now)).expect("timers");
    }
    assert_eq!(
        said(&mut rt, "say(log.join(' '));"),
        ["timer first false true true second later"]
    );
    assert_eq!(rt.next_timer_delay().expect("delay"), None);
}

fn a_busy_page_still_runs_idle_callbacks_with_a_timeout<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    rt.eval(
        r#"
        var log = [];
        onmessage = function() { postMessage(0, '*'); };
        postMessage(0, '*');
        requestIdleCallback(function(deadline) { log.push(deadline.didTimeout, deadline.timeRemaining()); }, { timeout: 20 });
        "#,
    )
    .expect("script");
    for now in 0..30 {
        rt.run_timers(64, f64::from(now)).expect("timers");
    }
    assert_eq!(said(&mut rt, "say(log.join(' '));"), ["true 0"]);
}

fn every_document_learns_that_the_page_is_hidden<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    rt.eval(
        r#"
        var log = [], inner = frames[0].document;
        document.onvisibilitychange = function(event) {
          log.push('page', document.hidden, document.visibilityState, event.bubbles, event.cancelable);
        };
        inner.addEventListener('visibilitychange', function() { log.push('frame', inner.visibilityState); });
        log.push(document.hidden);
        "#,
    )
    .expect("script");
    rt.set_page_hidden(true).expect("hide");
    rt.set_page_hidden(true).expect("hide again");
    rt.set_page_hidden(false).expect("show");
    assert_eq!(
        said(&mut rt, "say(log.join(' '), document.implementation.createHTMLDocument('').hidden);"),
        ["false page true hidden true false frame hidden page false visible true false frame visible|true"]
    );
}

fn private_names_are_gone<E: ScriptEngine>() {
    let mut rt = page::<E>("https://site.test/");
    let lines = said(
        &mut rt,
        r#"
        function left(global) {
          return ['__resizeBox', '__resizeStep', '__visibilityChanged', '__pageHidden', '__webIdl']
            .filter(function(name) { return name in global; }).join();
        }
        say(left(window), left(frames[0]));
        "#,
    );
    assert_eq!(lines, ["|"]);
}

macro_rules! both_engines {
    ($($name:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both_engines!(
    the_navigator_introduces_the_engine,
    window_members_can_be_replaced,
    the_history_has_an_interface,
    errors_can_be_reported,
    idle_callbacks_wait_for_a_quiet_moment,
    a_busy_page_still_runs_idle_callbacks_with_a_timeout,
    every_document_learns_that_the_page_is_hidden,
    private_names_are_gone,
);
