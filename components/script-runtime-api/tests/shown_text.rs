//! `innerText` and `outerText`: what they write, and where they read from.

use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::{ComputedStyleHandler, Runtime};

struct Shown;

impl ComputedStyleHandler for Shown {
    fn computed_value(&self, _node: u64, _property: &str) -> Option<String> {
        None
    }

    fn rendered_text(&self, _node: u64) -> Option<String> {
        Some("as shown".to_owned())
    }
}

fn console<E: ScriptEngine>(body: &str, is_shown: bool, source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    if is_shown {
        rt.set_computed_style_handler(Box::new(Shown));
    }
    rt.load_dom(&StaticDocument::parse(&format!(
        "<!doctype html><html><head></head><body>{body}</body></html>"
    )));
    rt.eval(
        "function by(id) { return document.getElementById(id); }
         function refused(call) { try { call(); } catch (error) { return error.name; } return 'done'; }
         function say() { console.log(Array.from(arguments, String).join('|')); }",
    )
    .expect("helpers");
    rt.eval(source).expect("script");
    rt.run_microtasks();
    let out = rt.host().borrow().console.clone();
    out
}

fn the_page_says_what_shows<E: ScriptEngine>() {
    let source = "say(by('a').innerText, by('a').outerText);";
    let body = "<p id=a>x  <b>y</b></p>";
    assert_eq!(console::<E>(body, true, source), ["as shown|as shown"]);
    assert_eq!(console::<E>(body, false, source), ["x  y|x  y"]);
}

fn line_breaks_become_elements<E: ScriptEngine>() {
    let lines = console::<E>(
        "<div id=a><i>old</i></div>",
        false,
        r#"
        var a = by('a');
        ['b<c', '1\n2', '\r\n1\r\r2\n', '', null, undefined, ' x '].forEach(function(value) {
          a.innerText = value;
          say(a.innerHTML, a.childNodes.length);
        });
        var count = 0;
        new MutationObserver(function(records) { count = records.length; }).observe(a, { childList: true });
        a.innerText = 'x\ny';
        Promise.resolve().then(function() { say(count); });
        "#,
    );
    assert_eq!(
        lines,
        [
            "b&lt;c|1",
            "1<br>2|3",
            "<br>1<br><br>2<br>|6",
            "|0",
            "|0",
            "undefined|1",
            " x |1",
            "1"
        ]
    );
}

fn outer_text_takes_the_place_of_the_element<E: ScriptEngine>() {
    let lines = console::<E>(
        "<div id=a>1<b>2</b>3</div><div id=c><b>2</b></div>",
        false,
        r#"
        var a = by('a'), c = by('c');
        a.append('4');
        a.children[0].outerText = 'x';
        say(a.innerHTML, a.childNodes.length, a.firstChild.data);
        a.replaceChildren('1', document.createElement('b'), '3');
        a.children[0].outerText = 'x\ny';
        say(a.innerHTML, a.childNodes.length);
        c.children[0].outerText = '';
        say(c.childNodes.length, c.firstChild.data === '');
        say(refused(function() { document.createElement('b').outerText = ''; }));
        "#,
    );
    assert_eq!(
        lines,
        [
            "1x34|2|1x3",
            "1x<br>y3|3",
            "1|true",
            "NoModificationAllowedError"
        ]
    );
}

fn only_html_elements_have_them<E: ScriptEngine>() {
    let lines = console::<E>(
        "<svg id=a>x</svg>",
        false,
        r#"
        var read = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'innerText').get;
        say(by('a').innerText, refused(function() { read.call(by('a')); }), refused(function() { read.call({}); }));
        "#,
    );
    assert_eq!(lines, ["undefined|TypeError|TypeError"]);
}

macro_rules! on_both_engines {
    ($($name:ident),+ $(,)?) => {
        mod boa {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })+
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })+
        }
    };
}

on_both_engines!(
    the_page_says_what_shows,
    line_breaks_become_elements,
    outer_text_takes_the_place_of_the_element,
    only_html_elements_have_them,
);
