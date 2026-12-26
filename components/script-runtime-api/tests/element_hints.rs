//! What elements tell editors, keyboards and translators, and their `data-` attributes.

use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn console<E: ScriptEngine>(body: &str, source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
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
    let out = rt.host().borrow().console.clone();
    out
}

fn some_hints_reach_what_is_inside<E: ScriptEngine>() {
    let lines = console::<E>(
        "<div translate=no spellcheck=FALSE writingsuggestions=false contenteditable>\
         <i id=a></i><b id=b translate spellcheck writingsuggestions=x contenteditable=false></b></div>\
         <i id=c translate=x contenteditable=x></i>",
        r#"
        ['a', 'b', 'c'].map(by).forEach(function(e) {
          say(e.translate, e.spellcheck, e.writingSuggestions, e.contentEditable, e.isContentEditable);
        });
        var c = by('c');
        c.translate = 0; c.spellcheck = ''; c.writingSuggestions = 'No'; c.contentEditable = 'PlainText-Only';
        say(c.outerHTML);
        c.contentEditable = 'INHERIT';
        say(c.hasAttribute('contenteditable'), refused(function() { c.contentEditable = ''; }));
        "#,
    );
    assert_eq!(
        lines,
        [
            "false|false|false|inherit|true",
            "true|true|true|false|false",
            "true|true|true|inherit|false",
            "<i id=\"c\" translate=\"no\" contenteditable=\"plaintext-only\" spellcheck=\"false\" \
             writingsuggestions=\"No\"></i>",
            "false|SyntaxError"
        ]
    );
}

fn controls_follow_their_form<E: ScriptEngine>() {
    let lines = console::<E>(
        "<form id=f autocapitalize=ON autocorrect=off><input id=a><input id=b autocapitalize=x autocorrect>\
         <input id=c type=email autocorrect=on><p id=d></p></form>",
        r#"
        ['f', 'a', 'b', 'c', 'd'].map(by).forEach(function(e) { say(e.autocapitalize, e.autocorrect); });
        var a = by('a');
        a.autocorrect = 1; a.autocapitalize = 'Words'; a.inputMode = 'TEL'; a.enterKeyHint = 'x';
        say(a.autocorrect, a.autocapitalize, a.inputMode, a.enterKeyHint, a.getAttribute('enterkeyhint'));
        "#,
    );
    assert_eq!(
        lines,
        [
            "sentences|false",
            "sentences|false",
            "sentences|true",
            "sentences|false",
            "|true",
            "true|words|tel||x"
        ]
    );
}

fn links_and_pictures_can_be_dragged<E: ScriptEngine>() {
    let lines = console::<E>(
        "<a id=a href=x></a><a id=b></a><img id=c><img id=d draggable=False><p id=e draggable=x></p>",
        r#"
        say.apply(null, ['a', 'b', 'c', 'd', 'e'].map(function(id) { return by(id).draggable; }));
        by('e').draggable = true;
        say(by('e').getAttribute('draggable'), refused(function() {
          Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'draggable').get.call({}); }));
        "#,
    );
    assert_eq!(lines, ["true|false|true|false|false", "true|TypeError"]);
}

fn data_attributes_are_a_map<E: ScriptEngine>() {
    let lines = console::<E>(
        "<p id=a data-foo-bar=1 data--baz=2 data-=3></p><svg id=b data-x=4></svg>",
        r#"
        var a = by('a'), map = a.dataset;
        say(map instanceof DOMStringMap, map === a.dataset, Object.keys(map).join(), map.fooBar, map.Baz, map['']);
        say(map['-baz'], '-baz' in map, 'toString' in map, delete map['-baz'], delete map.Baz, a.hasAttribute('data--baz'));
        map.newKey = 5; map['-'] = 6;
        say(a.getAttribute('data-new-key'), a.getAttribute('data--'), by('b').dataset.x);
        say(refused(function() { map['-foo'] = 1; }), refused(function() { map['foo '] = 1; }),
          refused(function() { new DOMStringMap(); }), document.createElementNS('test', 'test').dataset);
        var read = Object.getOwnPropertyDescriptor(map, 'fooBar');
        say(read.value, read.writable, read.enumerable, read.configurable);
        "#,
    );
    assert_eq!(
        lines,
        [
            "true|true|fooBar,Baz,|1|2|3",
            "undefined|false|true|true|true|false",
            "5|6|4",
            "SyntaxError|InvalidCharacterError|TypeError|undefined",
            "1|true|true|true"
        ]
    );
}

macro_rules! on_each_engine {
    ($($name:ident)*) => {
        mod boa {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_boa::BoaEngine>();
            })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test]
            fn $name() {
                super::$name::<script_engine_nova::NovaEngine>();
            })*
        }
    };
}

on_each_engine! {
    some_hints_reach_what_is_inside
    controls_follow_their_form
    links_and_pictures_can_be_dragged
    data_attributes_are_a_map
}
