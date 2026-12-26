//! The address of a page and what its fragment points to.

use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn page<E: ScriptEngine>(body: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(&format!(
        "<!doctype html><html><head></head><body>{body}</body></html>"
    )));
    rt.eval(
        r#"
        function by(id) { return document.getElementById(id); }
        function refused(call) { try { call(); } catch (error) { return error.name; } return 'done'; }
        function say() { console.log(Array.from(arguments, String).join('|')); }
        function listen(id, type) {
          by(id).addEventListener(type, function(event) { say(id, type, event.oldState, event.newState); });
        }
        "#,
    )
    .expect("helpers");
    rt
}

fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) {
    rt.eval(source).expect("script");
    settle(rt);
}

fn settle<E: ScriptEngine>(rt: &mut Runtime<E>) {
    rt.run_microtasks();
    for _ in 0..3 {
        rt.run_timers(100, 0.0).expect("tasks");
        rt.run_microtasks();
    }
}

fn said<E: ScriptEngine>(rt: &Runtime<E>) -> Vec<String> {
    std::mem::take(&mut rt.host().borrow_mut().console)
}

fn a_fragment_opens_what_hides_its_target<E: ScriptEngine>() {
    let mut rt = page::<E>(
        "<details id=a><summary><b id=s>a</b></summary><div id=h hidden=until-found><p id=\"t t\" tabindex=0>there</p></div></details>",
    );
    rt.set_base_url("https://example.test/page")
        .expect("address");
    run(
        &mut rt,
        r#"
        listen('a', 'toggle');
        document.addEventListener('beforematch', function(event) { say(event.type, event.target.id, by('a').open); });
        window.addEventListener('hashchange', function() { say('hashchange', location.hash); });
        location.hash = '#s'; say(by('a').open, document.querySelector(':target').id);
        location.hash = '#t%20t';
        say(by('a').open, by('h').hidden, document.activeElement.id, document.querySelector(':target').id);
        location.hash = '#none'; say(document.querySelector(':target'));
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "false|s",
            "beforematch|h|false",
            "true|false|t t|t t",
            "null",
            "hashchange|#none",
            "hashchange|#none",
            "a|toggle|closed|open",
            "hashchange|#none",
        ]
    );
}

fn scripts_set_the_parts_of_the_address<E: ScriptEngine>() {
    let mut rt = page::<E>("");
    rt.set_base_url("https://example.test/page?a#b")
        .expect("address");
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = asked.clone();
    rt.set_top_level_navigation_policy(move |url| {
        seen.borrow_mut().push(url.to_owned());
        false
    });
    run(
        &mut rt,
        r#"
        location.hash = 'b'; location.hash = '#c d'; say(location.href);
        location.search = 'x=1'; location.pathname = 'there'; location.port = 81; location.protocol = 'http';
        location.protocol = 'data'; say(refused(function() { location.protocol = '1x'; }));
        location.hash = ''; say(location.href);
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "https://example.test/page?a#c%20d",
            "SyntaxError",
            "https://example.test/page?a#",
        ]
    );
    assert_eq!(
        *asked.borrow(),
        [
            "https://example.test/page?x=1#c%20d",
            "https://example.test/there?a#c%20d",
            "https://example.test:81/page?a#c%20d",
            "http://example.test/page?a#c%20d",
        ]
    );
}

fn small_things_of_a_page<E: ScriptEngine>() {
    let mut rt = page::<E>("<p id=p></p>");
    run(
        &mut rt,
        r#"
        say(CSS.escape('0a-_b c\0d'), CSS.escape('-'), CSS.escape('-1'), CSS.escape('--x'), CSS.escape('\x7fé.'));
        by('p').dataset[';foo'] = 'bar'; say(by('p').attributes[1].name, refused(function() { by('p').dataset['a b'] = ''; }));
        say(document.implementation.createDocumentType('', '', '').name === '',
          refused(function() { document.implementation.createDocumentType('a>', '', ''); }));
        say(refused(function() { by('p').scrollIntoView({ block: 'middle' }); }), refused(function() { by('p').scrollIntoView(false); }));
        "#,
    );
    assert_eq!(
        said(&rt),
        [
            "\\30 a-_b\\ c\u{FFFD}d|\\-|-\\31 |--x|\\7f \u{e9}\\.",
            "data-;foo|InvalidCharacterError",
            "true|InvalidCharacterError",
            "TypeError|done",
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
    a_fragment_opens_what_hides_its_target,
    scripts_set_the_parts_of_the_address,
    small_things_of_a_page,
);
