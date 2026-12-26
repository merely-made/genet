//! What `addEventListener` takes besides the listener: signals that take it away again, and which
//! listeners can't keep a page from scrolling.

use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn said<E: ScriptEngine>(source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><body><div id=box></div></body></html>",
    ));
    rt.eval("function say() { console.log(Array.from(arguments, String).join('|')); }")
        .expect("helper");
    rt.eval(source).expect("script");
    rt.run_microtasks();
    let said = std::mem::take(&mut rt.host().borrow_mut().console);
    said
}

fn a_signal_takes_its_listeners_away<E: ScriptEngine>() {
    let said = said::<E>(
        r#"
        var target = new EventTarget(), control = new AbortController(), count = 0;
        var add = function(options) { target.addEventListener('ring', function() { count++; }, options); };
        add({ signal: control.signal });
        add({ signal: control.signal, once: true });
        add({ signal: AbortSignal.abort() });
        add();
        target.dispatchEvent(new Event('ring')); say(count);
        target.dispatchEvent(new Event('ring')); say(count);
        control.abort();
        target.dispatchEvent(new Event('ring')); say(count);
        add({ signal: control.signal });
        target.dispatchEvent(new Event('ring')); say(count);
        [null, {}, 1].forEach(function(signal) {
          try { target.addEventListener('ring', null, { signal: signal }); say('taken'); }
          catch (error) { say(error.name); }
        });
        try { target.addEventListener('ring', null, { signal: undefined }); say('taken'); }
        catch (error) { say(error.name); }
        "#,
    );
    assert_eq!(
        said,
        [
            "3",
            "5",
            "6",
            "7",
            "TypeError",
            "TypeError",
            "TypeError",
            "taken"
        ]
    );
}

fn a_listener_can_abort_the_ones_after_it<E: ScriptEngine>() {
    let said = said::<E>(
        r#"
        var target = new EventTarget(), control = new AbortController();
        target.addEventListener('ring', function() { say('first'); control.abort(); }, { signal: control.signal });
        target.addEventListener('ring', function() { say('second'); }, { signal: control.signal });
        target.dispatchEvent(new Event('ring'));
        target.dispatchEvent(new Event('ring'));
        "#,
    );
    assert_eq!(said, ["first"]);
}

fn scrolling_does_not_wait_for_listeners_on_the_page<E: ScriptEngine>() {
    let said = said::<E>(
        r#"
        function prevents(target, type, options) {
          var event = new Event(type, { cancelable: true, bubbles: true });
          var listener = function(event) { event.preventDefault(); };
          target.addEventListener(type, listener, options);
          target.dispatchEvent(event);
          target.removeEventListener(type, listener, options);
          return event.defaultPrevented;
        }
        var box = document.getElementById('box');
        var targets = [window, document, document.documentElement, document.body, box, new EventTarget()];
        ['wheel', 'mousewheel', 'touchstart', 'touchmove', 'touchend'].forEach(function(type) {
          say(type, targets.map(function(target) { return +prevents(target, type); }).join(''),
            targets.map(function(target) { return +prevents(target, type, { passive: false }); }).join(''),
            targets.map(function(target) { return +prevents(target, type, { passive: true }); }).join(''));
        });
        "#,
    );
    assert_eq!(
        said,
        [
            "wheel|000011|111111|000000",
            "mousewheel|000011|111111|000000",
            "touchstart|000011|111111|000000",
            "touchmove|000011|111111|000000",
            "touchend|111111|111111|000000",
        ]
    );
}

macro_rules! on_both {
    ($($name:ident),* $(,)?) => {
        mod bole {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod vano {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

on_both!(
    a_signal_takes_its_listeners_away,
    a_listener_can_abort_the_ones_after_it,
    scrolling_does_not_wait_for_listeners_on_the_page,
);
