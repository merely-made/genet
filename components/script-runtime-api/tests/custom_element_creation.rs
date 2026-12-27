//! How custom elements come into being: by script, by copy, by upgrade and by the parser.
use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

const HELPERS: &str = r#"
    function by(id) { return document.getElementById(id); }
    function refused(call) { try { call(); } catch (error) { return error.name || String(error); } return 'done'; }
    function say() { console.log(Array.from(arguments, String).join('|')); }
    onerror = function(message, file, line, column, error) { say('error', error.name || error); return true; };
    class Told extends HTMLElement {
      static observedAttributes = ['a'];
      constructor() { super(); say(this.id, 'made', this.attributes.length, this.childNodes.length, this.isConnected); }
      connectedCallback() { say(this.id, 'connected', this.childNodes.length); }
      disconnectedCallback() { say(this.id, 'disconnected'); }
      attributeChangedCallback(name, before, now) { say(this.id, name, before, now); }
    }
"#;

fn page<E: ScriptEngine>(body: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(&format!(
        "<!doctype html><html><head></head><body>{body}</body></html>"
    )));
    rt.eval(HELPERS).expect("helpers");
    rt
}

fn parsed<E: ScriptEngine>(body: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.parse_document_interleaved(
        &format!("<!doctype html><html><head><script>{HELPERS}</script></head><body>{body}"),
        &NoScriptLoader,
    );
    rt.run_microtasks();
    let said = std::mem::take(&mut rt.host().borrow_mut().console);
    said
}

fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> Vec<String> {
    rt.eval(source).expect("script");
    rt.run_microtasks();
    std::mem::take(&mut rt.host().borrow_mut().console)
}

fn a_constructor_that_fails_leaves_an_unknown_element<E: ScriptEngine>() {
    let mut rt = page::<E>("");
    let said = run(
        &mut rt,
        r#"
        function make(name, build) {
          customElements.define(name, class extends HTMLElement { constructor() { return build(super()); } });
          var element = document.createElement(name);
          say(name, element instanceof HTMLUnknownElement, element.matches(':defined'), element.localName);
        }
        make('x-throws', function() { throw new RangeError('no'); });
        make('x-other', function() { return document.createElement('div'); });
        make('x-text', function() { return document.createTextNode(''); });
        make('x-child', function(me) { me.appendChild(document.createElement('p')); return me; });
        make('x-attribute', function(me) { me.setAttribute('a', ''); return me; });
        make('x-parent', function(me) { document.createElement('p').appendChild(me); return me; });
        make('x-moved', function(me) { document.implementation.createHTMLDocument('').adoptNode(me); return me; });
        make('x-fine', function(me) { return me; });
        "#,
    );
    assert_eq!(
        said,
        [
            "error|RangeError",
            "x-throws|true|false|x-throws",
            "error|NotSupportedError",
            "x-other|true|false|x-other",
            "error|TypeError",
            "x-text|true|false|x-text",
            "error|NotSupportedError",
            "x-child|true|false|x-child",
            "error|NotSupportedError",
            "x-attribute|true|false|x-attribute",
            "error|NotSupportedError",
            "x-parent|true|false|x-parent",
            "error|NotSupportedError",
            "x-moved|true|false|x-moved",
            "x-fine|false|true|x-fine",
        ],
    );
}

fn the_is_value_is_kept_without_an_attribute<E: ScriptEngine>() {
    let mut rt = page::<E>("<button is=x-b id=page></button>");
    let said = run(
        &mut rt,
        r#"
        class B extends HTMLButtonElement { constructor() { super(); this.made = true; } }
        var early = document.createElement('button', { is: 'x-b' });
        say(early.matches(':defined'), by('page').matches(':defined'), document.createElement('button', 'x-b').matches(':defined'));
        customElements.define('x-b', B, { extends: 'button' });
        say(by('page').made, early.made);
        document.body.appendChild(early);
        say(early.made, early.hasAttribute('is'), early.outerHTML);
        early.setAttribute('is', 'other');
        say(early.outerHTML, early.cloneNode().made);
        early.removeAttribute('is');
        say(early.cloneNode().outerHTML, new B().outerHTML);
        var plain = document.createElement('button');
        plain.setAttribute('is', 'x-b');
        say(plain.made, plain.cloneNode().made);
        say(document.createElement('div', { is: 'x-b' }).constructor.name, document.createElement('x-b').constructor.name);
        "#,
    );
    assert_eq!(
        said,
        [
            "false|false|true",
            "true|undefined",
            "true|false|<button is=\"x-b\"></button>",
            "<button is=\"other\"></button>|true",
            "<button is=\"x-b\"></button>|<button is=\"x-b\"></button>",
            "undefined|undefined",
            "HTMLDivElement|HTMLElement",
        ],
    );
}

fn each_element_finishes_its_reactions_before_the_next<E: ScriptEngine>() {
    let mut rt = page::<E>("<x-t id=one a=1 b=2><x-t id=two a=3></x-t></x-t>");
    let said = run(
        &mut rt,
        r#"
        customElements.define('x-t', Told);
        say('defined');
        document.body.innerHTML = '<x-t id=three a=4></x-t>';
        "#,
    );
    assert_eq!(
        said,
        [
            "one|made|3|1|true",
            "one|a|null|1",
            "one|connected|1",
            "two|made|2|0|true",
            "two|a|null|3",
            "two|connected|0",
            "defined",
            "one|disconnected",
            "two|disconnected",
            "three|made|2|0|true",
            "three|a|null|4",
            "three|connected|0",
        ],
    );
}

fn copies_and_fragments_become_custom_by_reaction<E: ScriptEngine>() {
    let mut rt = page::<E>("<template id=t><x-t id=inside a=1></x-t></template>");
    let said = run(
        &mut rt,
        r#"
        customElements.define('x-t', Told);
        var held = by('t').content.firstChild;
        say(held.constructor.name, held.cloneNode(true).constructor.name);
        var copy = document.importNode(held, true);
        say(copy.constructor.name);
        var box = document.createElement('div');
        box.innerHTML = '<x-t id=box a=2></x-t>';
        say(box.firstChild.constructor.name);
        var other = document.implementation.createHTMLDocument('');
        other.body.innerHTML = '<x-t id=other></x-t>';
        say(other.body.firstChild.constructor.name, other.createElement('x-t').constructor.name);
        document.body.appendChild(other.body.firstChild);
        "#,
    );
    assert_eq!(
        said,
        [
            "HTMLElement|HTMLElement",
            "inside|made|2|0|false",
            "inside|a|null|1",
            "Told",
            "box|made|2|0|false",
            "box|a|null|2",
            "Told",
            "HTMLElement|HTMLElement",
            "other|made|1|0|true",
            "other|connected|0",
        ],
    );
}

fn a_failed_upgrade_is_reported_once<E: ScriptEngine>() {
    let mut rt = page::<E>("<x-f id=f></x-f><x-s id=s></x-s><x-d id=d></x-d>");
    let said = run(
        &mut rt,
        r#"
        var tries = 0;
        customElements.define('x-f', class extends HTMLElement { constructor() { super(); tries++; throw new EvalError(); } });
        customElements.upgrade(by('f'));
        document.body.appendChild(by('f'));
        say(tries, by('f').matches(':defined'), by('f').constructor.name);
        customElements.define('x-s', class extends HTMLElement { constructor() { super(); return document.createElement('x-s'); } });
        by('d').attachShadow({ mode: 'open' });
        customElements.define('x-d', class extends HTMLElement { static disabledFeatures = ['shadow']; });
        say(by('d').matches(':defined'), refused(function() { document.createElement('x-d').attachShadow({ mode: 'open' }); }));
        "#,
    );
    assert_eq!(said[..2], ["error|EvalError", "1|false|"]);
    assert_eq!(
        said[said.len() - 2..],
        ["error|NotSupportedError", "false|NotSupportedError"]
    );
    assert!(
        said[2..said.len() - 2].contains(&"error|TypeError".to_owned()),
        "{said:?}"
    );
}

fn one_element_is_constructed_once<E: ScriptEngine>() {
    let mut rt = page::<E>("<x-n id=n></x-n>");
    let said = run(
        &mut rt,
        r#"
        var made = [];
        customElements.define('x-n', class N extends HTMLElement {
          constructor(plain) {
            if (!plain) made.push(new N(true));
            super();
            made.push(this);
          }
        });
        say(made.length, made[0] === by('n'), made[1] === by('n'), made[0] === made[1]);
        customElements.define('x-twice', class extends HTMLElement {
          constructor() { super(); say(refused(function() { Reflect.construct(HTMLElement, [], this.constructor); }.bind(this))); }
        });
        document.body.innerHTML = '<x-twice></x-twice>';
        "#,
    );
    assert_eq!(said, ["error|TypeError", "2|true|true|true", "TypeError"]);
}

fn moving_an_element_calls_its_own_callback<E: ScriptEngine>() {
    let mut rt = page::<E>("<div id=a><x-m id=m></x-m><x-t id=t></x-t></div><div id=b></div>");
    let said = run(
        &mut rt,
        r#"
        customElements.define('x-m', class extends Told { connectedMoveCallback() { say(this.id, 'moved', this.parentNode.id); } });
        customElements.define('x-t', Told);
        say('now');
        by('b').moveBefore(by('m'), null);
        by('b').moveBefore(by('t'), null);
        "#,
    );
    let from = said.iter().position(|line| line == "now").expect("now");
    assert_eq!(
        said[from + 1..],
        ["m|moved|b", "t|disconnected", "t|connected|0"]
    );
}

fn the_parser_builds_elements_before_it_places_them<E: ScriptEngine>() {
    let said = parsed::<E>(
        r#"<script>
          customElements.define('x-t', Told);
          class Late extends HTMLElement {
            constructor() {
              super();
              Promise.resolve().then(function() { say('microtask'); });
              var last = document.body.lastChild;
              say(last.id || last.data.trim(), this.parentNode, refused(function() { document.write('x'); }));
            }
            connectedCallback() { say('placed', this.previousSibling.id, this.childNodes.length); }
          }
          customElements.define('x-late', Late);
        </script><p id=p></p><x-t id=one a=1>text</x-t><x-late id=late></x-late>"#,
    );
    assert_eq!(
        said,
        [
            "|made|0|0|false",
            "one|a|null|1",
            "one|connected|0",
            "one|null|InvalidStateError",
            "placed|one|0",
            "microtask",
        ],
    );
}

fn the_parser_goes_on_when_a_constructor_fails<E: ScriptEngine>() {
    let said = parsed::<E>(
        r#"<script>
          customElements.define('x-bad', class extends HTMLElement { constructor() { super(); throw new RangeError(); } });
          customElements.define('x-b', class extends HTMLButtonElement { constructor() { super(); this.made = this.attributes.length; } }, { extends: 'button' });
        </script><x-bad id=bad a=1>in<b>side</b></x-bad><button is=x-b id=b a=1>go</button>
        <script>say(by('bad') instanceof HTMLUnknownElement, by('bad').outerHTML); say(by('b').made, by('b').outerHTML);</script>"#,
    );
    assert_eq!(
        said,
        [
            "error|RangeError",
            "true|<x-bad id=\"bad\" a=\"1\">in<b>side</b></x-bad>",
            "0|<button is=\"x-b\" id=\"b\" a=\"1\">go</button>",
        ],
    );
}

fn written_elements_are_built_as_they_are_parsed<E: ScriptEngine>() {
    let said = parsed::<E>(
        r#"<script>
          customElements.define('x-t', Told);
          document.write('<x-t id=w a=1><x-t id=v></x-t></x-t>');
          say(by('v').parentNode === by('w'), by('w') instanceof Told);
        </script>"#,
    );
    assert_eq!(
        said,
        [
            "|made|0|0|false",
            "w|a|null|1",
            "w|connected|0",
            "|made|0|0|false",
            "v|connected|0",
            "true|true",
        ],
    );
}

fn detached_markup_is_upgraded_at_once<E: ScriptEngine>() {
    let mut rt = page::<E>("<div id=host></div>");
    let said = run(
        &mut rt,
        r#"
        customElements.define('x-t', Told);
        var root = document.createElement('div').attachShadow({ mode: 'open' });
        root.innerHTML = '<x-t id=shadow></x-t>';
        var range = document.createRange();
        range.selectNodeContents(by('host'));
        var fragment = range.createContextualFragment('<x-t id=range></x-t>');
        say(fragment.firstChild instanceof Told);
        customElements.define('x-c', class extends HTMLElement {
          static formAssociated = true;
          constructor() { super(); this.attachInternals(); }
          formDisabledCallback(is) { say(this.id, 'disabled', is); }
        });
        by('host').innerHTML = '<fieldset disabled><x-c id=c></x-c></fieldset><x-c id=d disabled></x-c>';
        say('set');
        "#,
    );
    assert_eq!(
        said,
        [
            "shadow|made|1|0|false",
            "range|made|1|0|false",
            "true",
            "c|disabled|true",
            "d|disabled|true",
            "set",
        ],
    );
}

fn the_children_of_a_shadow_root_can_be_placed<E: ScriptEngine>() {
    let mut rt = page::<E>("<div id=host></div><template id=t><p></p></template>");
    let said = run(
        &mut rt,
        r#"
        customElements.define('x-t', Told);
        var root = by('host').attachShadow({ mode: 'open' });
        root.innerHTML = '<i></i><x-t id=x></x-t>';
        var other = document.implementation.createHTMLDocument('');
        say(other.body.appendChild(root) === root, root.childNodes.length, other.body.innerHTML);
        say(refused(function() { by('host').appendChild(by('host').shadowRoot); }));
        var contents = by('t').content;
        say(document.adoptNode(contents) === contents, contents.ownerDocument === document);
        "#,
    );
    assert_eq!(
        said,
        [
            "x|made|1|0|true",
            "x|connected|0",
            "x|disconnected",
            "x|connected|0",
            "true|0|<i></i><x-t id=\"x\"></x-t>",
            "done",
            "true|false",
        ],
    );
}

fn a_built_in_the_parser_placed_keeps_its_class<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(HELPERS).expect("helpers");
    rt.parse_document_interleaved(
        "<script>class Mine extends HTMLFormElement { constructor() { super(); throw new RangeError(); } }\
         customElements.define('x-form', Mine, { extends: 'form' });</script>\
         <form id=f is=x-form><input></form>",
        &NoScriptLoader,
    );
    rt.collect_garbage();
    rt.collect_garbage();
    let said = run(&mut rt, "say(by('f') instanceof Mine);");
    assert_eq!(said, ["error|RangeError", "true"]);
}

macro_rules! both_engines {
    ($($body:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $body() { super::$body::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $body() { super::$body::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both_engines!(
    a_constructor_that_fails_leaves_an_unknown_element,
    the_is_value_is_kept_without_an_attribute,
    each_element_finishes_its_reactions_before_the_next,
    copies_and_fragments_become_custom_by_reaction,
    a_failed_upgrade_is_reported_once,
    one_element_is_constructed_once,
    moving_an_element_calls_its_own_callback,
    the_parser_builds_elements_before_it_places_them,
    the_parser_goes_on_when_a_constructor_fails,
    written_elements_are_built_as_they_are_parsed,
    detached_markup_is_upgraded_at_once,
    the_children_of_a_shadow_root_can_be_placed,
    a_built_in_the_parser_placed_keeps_its_class,
);
