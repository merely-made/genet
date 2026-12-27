//! Parts of a page that have their own set of custom elements.
use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

const HELPERS: &str = r#"
    function by(id) { return document.getElementById(id); }
    function refused(call) { try { call(); } catch (error) { return error.name || String(error); } return 'done'; }
    function say() { console.log(Array.from(arguments, String).join('|')); }
    onerror = function(message, file, line, column, error) { say('error', error.name || error); return true; };
    function named(name) {
      return class extends HTMLElement {
        constructor() { super(); this.kind = name; }
        connectedCallback() { say(name, 'connected', this.id); }
      };
    }
    function kind(node) { return node.kind || '-'; }
    var own = new CustomElementRegistry();
    function whose(node) {
      var registry = node.customElementRegistry;
      return registry === null ? 'none' : registry === customElements ? 'page' : registry === own ? 'own' : 'other';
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

fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> Vec<String> {
    rt.eval(source).expect("script");
    rt.run_microtasks();
    std::mem::take(&mut rt.host().borrow_mut().console)
}

fn a_shadow_root_uses_its_own_definitions<E: ScriptEngine>() {
    let mut rt = page::<E>("<div id=host></div><x-a id=outside></x-a>");
    let said = run(
        &mut rt,
        r#"
        var root = by('host').attachShadow({ mode: 'open', customElementRegistry: own });
        root.innerHTML = '<x-a id=inside></x-a><p><x-b id=deep></x-b></p>';
        var inside = root.getElementById('inside');
        say(whose(root), whose(inside), whose(by('host')), whose(by('outside')), whose(document));
        customElements.define('x-a', named('page'));
        say(kind(by('outside')), kind(inside));
        own.define('x-a', named('own'));
        own.define('x-b', named('deep'));
        say(kind(by('outside')), kind(inside), kind(root.getElementById('deep')));
        inside.innerHTML = '<x-a id=later></x-a>';
        say(kind(inside.firstChild), whose(inside.firstChild));
        say(refused(function() { own.define('x-c', named('c'), { extends: 'p' }); }));
        say(own.get('x-b') !== undefined, customElements.get('x-b') === undefined);
        "#,
    );
    assert_eq!(
        said,
        [
            "own|own|page|page|page",
            "page|connected|outside",
            "page|-",
            "own|connected|inside",
            "deep|connected|deep",
            "page|own|deep",
            "own|connected|later",
            "own|own",
            "NotSupportedError",
            "true|true",
        ]
    );
}

fn elements_are_made_with_a_given_registry<E: ScriptEngine>() {
    let mut rt = page::<E>("");
    let said = run(
        &mut rt,
        r#"
        customElements.define('x-a', named('page'));
        own.define('x-a', named('own'));
        function make(options) { var node = document.createElement('x-a', options); return kind(node) + ' ' + whose(node); }
        say(make(), make({ customElementRegistry: own }), make({ customElementRegistry: null }));
        say(refused(function() { document.createElement('p', { is: 'x-p', customElementRegistry: own }); }),
          refused(function() { document.createElement('p', { customElementRegistry: {} }); }));
        var other = document.implementation.createHTMLDocument('');
        var inert = other.createElement('x-a');
        say(whose(other), kind(inert), whose(inert));
        say(refused(function() { other.createElement('p', { customElementRegistry: customElements }); }));
        say(kind(other.createElement('x-a', { customElementRegistry: own })));
        document.body.appendChild(inert);
        say(kind(inert), whose(inert));
        var bare = document.createElement('x-a', { customElementRegistry: null });
        bare.innerHTML = '<x-a></x-a>';
        document.body.appendChild(bare);
        say(kind(bare), kind(bare.firstChild), whose(bare.firstChild));
        own.initialize(bare);
        say(kind(bare), kind(bare.firstChild), whose(bare));
        "#,
    );
    assert_eq!(
        said,
        [
            "page page|own own|- none",
            "NotSupportedError|TypeError",
            "none|-|none",
            "NotSupportedError",
            "error|NotSupportedError",
            "-",
            "page|connected|",
            "page|page",
            "-|-|none",
            "own|connected|",
            "own|connected|",
            "own|own|own",
        ]
    );
}

fn copies_keep_or_find_a_registry<E: ScriptEngine>() {
    let mut rt = page::<E>("<template id=t><x-a><x-b></x-b></x-a></template>");
    let said = run(
        &mut rt,
        r#"
        own.define('x-a', named('own'));
        customElements.define('x-b', named('page'));
        var content = by('t').content;
        function look(copy) {
          var a = copy.firstChild || copy, b = a.firstChild;
          return [kind(a), whose(a), b ? kind(b) + ' ' + whose(b) : 'empty'].join(' ');
        }
        say(whose(content.firstChild), look(document.importNode(content, true)));
        say(look(document.importNode(content, { customElementRegistry: own })));
        say(document.importNode(content, { selfOnly: true }).childNodes.length);
        say(refused(function() { document.importNode(content, { customElementRegistry: null }); }));
        var mine = document.createElement('x-a', { customElementRegistry: own });
        say(look(mine.cloneNode()), look(document.importNode(mine, true)));
        var host = document.createElement('div');
        var root = host.attachShadow({ mode: 'open', clonable: true, serializable: true, customElementRegistry: own });
        root.innerHTML = '<x-a></x-a>';
        var copy = host.cloneNode(true).shadowRoot;
        say(whose(copy), look(copy), refused(function() { root.cloneNode(); }));
        say(host.getHTML({ serializableShadowRoots: true }));
        say(host.getHTML(), host.getHTML({ shadowRoots: [root] }).length > 0);
        mine.appendChild(document.createElement('p'));
        var place = document.createElement('div');
        place.appendChild(mine);
        say(place.innerHTML);
        "#,
    );
    assert_eq!(
        said,
        [
            "none|- page page page",
            "own own - own",
            "0",
            "TypeError",
            "own own empty|own own empty",
            "own|own own empty|NotSupportedError",
            "<template shadowrootmode=\"open\" shadowrootserializable=\"\" shadowrootclonable=\"\" \
             shadowrootcustomelementregistry=\"\"><x-a></x-a></template>",
            "|true",
            "<x-a customelementregistry=\"\"><p></p></x-a>",
        ]
    );
}

fn the_parser_asks_the_registry_of_the_place<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.parse_document_interleaved(
        &format!(
            "<!doctype html><html><head><script>{HELPERS}\
             customElements.define('x-a', named('page'));</script></head><body>\
             <x-a id=one></x-a>\
             <div customelementregistry id=bare><x-a id=two></x-a></div>\
             <div id=host><template shadowrootmode=open shadowrootcustomelementregistry>\
             <x-a id=three></x-a></template></div>\
             <script>\
             var root = by('host').shadowRoot, three = root.getElementById('three');\
             say(kind(by('one')), kind(by('two')), whose(by('two')), whose(by('bare')));\
             say(whose(root), whose(three), kind(three));\
             own.define('x-a', named('own'));\
             own.initialize(root);\
             say(whose(root), whose(three), kind(three));\
             </script>"
        ),
        &NoScriptLoader,
    );
    rt.run_microtasks();
    let said = std::mem::take(&mut rt.host().borrow_mut().console);
    assert_eq!(
        said,
        [
            "page|connected|one",
            "page|-|none|none",
            "none|none|-",
            "own|connected|three",
            "own|own|own",
        ]
    );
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
    a_shadow_root_uses_its_own_definitions,
    elements_are_made_with_a_given_registry,
    copies_keep_or_find_a_registry,
    the_parser_asks_the_registry_of_the_place,
);
