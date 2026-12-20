use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn console<E: ScriptEngine>(source: &str) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><body></body></html>",
    ));
    rt.eval(source).expect("script");
    let out = rt.host().borrow().console.clone();
    out
}

fn tag_name_folds_only_html_in_html_document<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var H = 'http://www.w3.org/1999/xhtml';\
             var S = 'http://www.w3.org/2000/svg';\
             console.log([document.createElementNS(H, 'I').tagName,\
                          document.createElementNS(H, 'i').tagName,\
                          document.createElementNS(H, 'x:b').tagName].join(','));\
             console.log([document.createElementNS(S, 'svg').tagName,\
                          document.createElementNS(S, 'SVG').tagName,\
                          document.createElementNS(S, 's:SVG').tagName,\
                          document.createElementNS(S, 'textPath').tagName].join(','));\
             console.log(document.createElementNS('http://example.com/', 'mixedCase').tagName);\
             var el = document.createElementNS(H, 'I');\
             console.log(el.localName + ',' + el.nodeName + ',' + el.prefix);"
        ),
        vec!["I,I,X:B", "svg,SVG,s:SVG,textPath", "mixedCase", "I,I,null",],
    );
}

fn tag_name_follows_the_node_document<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var H = 'http://www.w3.org/1999/xhtml';\
             var xml = new DOMParser().parseFromString(\
               '<div xmlns=\"http://www.w3.org/1999/xhtml\">Test</div>', 'text/xml');\
             console.log(xml.documentElement.tagName + ',' +\
                         document.importNode(xml.documentElement, true).tagName);\
             var d1 = document.implementation.createDocument(H, 'div', null);\
             console.log(d1.documentElement.tagName + ',' +\
                         document.importNode(d1.documentElement, true).tagName);\
             var d2 = document.implementation.createDocument(H, 'foo:div', null);\
             console.log(d2.documentElement.tagName + ',' +\
                         document.importNode(d2.documentElement, true).tagName);\
             console.log(d1.createElement('DiV').tagName + ',' +\
                         document.createElement('DiV').tagName);"
        ),
        vec!["div,DIV", "div,DIV", "foo:div,FOO:DIV", "DiV,DIV"],
    );
}

fn custom_element_names_are_case_sensitive<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var H = 'http://www.w3.org/1999/xhtml';\
             function iface(e) { return Object.prototype.toString.call(e).slice(8, -1); }\
             console.log([iface(document.createElementNS(H, 'foo-bar')),\
                          iface(document.createElementNS(H, 'foo-BAR')),\
                          iface(document.createElementNS(H, '\\u00e5-bar')),\
                          iface(document.createElement('\\u00c5-BAR')),\
                          iface(document.createElementNS(H, 'DIV')),\
                          iface(document.createElement('DIV'))].join(','));\
             console.log(document.createElementNS(H, 'foo-BAR').tagName + ',' +\
                         document.createElementNS(H, 'foo-BAR').localName);\
             console.log(document.createElement('\\u00c5-BAR').localName);"
        ),
        vec![
            "HTMLElement,HTMLUnknownElement,HTMLUnknownElement,\
             HTMLUnknownElement,HTMLUnknownElement,HTMLDivElement",
            "FOO-BAR,foo-BAR",
            "\u{c5}-bar",
        ],
    );
}

fn custom_element_definitions_do_not_fold<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var H = 'http://www.w3.org/1999/xhtml';\
             class FooBar extends HTMLElement {}\
             customElements.define('foo-bar', FooBar);\
             console.log((document.createElement('foo-bar') instanceof FooBar) + ',' +\
                         (document.createElementNS(H, 'foo-BAR') instanceof FooBar));\
             var bad = false;\
             try { customElements.define('foo-BAR', class extends HTMLElement {}); }\
             catch (e) { bad = e.name; }\
             console.log(String(bad));"
        ),
        vec!["true,false", "SyntaxError"],
    );
}

fn window_and_document_are_unforgeable<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "function d(n) {\
               var x = Object.getOwnPropertyDescriptor(globalThis, n);\
               return n + ':' + (typeof x.get === 'function') + ',' + (x.set === undefined) +\
                      ',' + x.configurable + ',' + x.enumerable;\
             }\
             console.log(d('window'));\
             console.log(d('document'));\
             console.log((window === globalThis) + ',' + (document === globalThis.document));\
             var deleted = true;\
             try { deleted = delete globalThis.window; } catch (e) { deleted = 'threw'; }\
             console.log(String(deleted) + ',' + ('window' in globalThis));\
             var threw = 'no';\
             try { Object.defineProperty(globalThis, 'window', { value: 1 }); }\
             catch (e) { threw = e.name; }\
             console.log(threw + ',' + (window === globalThis));"
        ),
        vec![
            "window:true,true,false,true",
            "document:true,true,false,true",
            "true,true",
            "false,true",
            "TypeError,true",
        ],
    );
}

fn self_is_replaceable_on_window<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var x = Object.getOwnPropertyDescriptor(globalThis, 'self');\
             console.log((typeof x.get === 'function') + ',' + (typeof x.set === 'function') +\
                         ',' + x.configurable + ',' + x.enumerable + ',' + (self === globalThis));\
             self = 42;\
             var y = Object.getOwnPropertyDescriptor(globalThis, 'self');\
             console.log(self + ',' + y.value + ',' + y.writable + ',' + y.configurable +\
                         ',' + y.enumerable + ',' + (y.get === undefined));"
        ),
        vec!["true,true,true,true,true", "42,42,true,true,true,true"],
    );
}

fn namespace_attributes_and_live_tag_queries<E: ScriptEngine>() {
    assert_eq!(console::<E>(r#"
      var H = 'http://www.w3.org/1999/xhtml', S = 'http://www.w3.org/2000/svg';
      var xml = document.implementation.createDocument(null, 'root', null);
      var xhtml = document.implementation.createDocument(H, 'root', null);
      var parsed = new DOMParser().parseFromString('<root/>', 'application/xhtml+xml');
      console.log([xml.createElement('DiV').namespaceURI, xhtml.createElement('DiV').namespaceURI,
        parsed.createElement('DiV').namespaceURI, xhtml.createElement('DiV').localName].join('|'));
      var e = xml.createElementNS(H, 'div'); xml.documentElement.appendChild(e);
      e.setAttribute('DaTa-Å', 'one'); e.setAttribute('data-Å', 'two');
      console.log([e.getAttribute('DaTa-Å'), e.getAttribute('data-Å'), e.hasAttribute('DATA-Å')].join('|'));
      document.body.appendChild(e);
      console.log([e.getAttribute('DATA-Å'), e.hasAttribute('DATA-Å')].join('|'));
      e.removeAttribute('DATA-Å'); console.log([e.getAttribute('data-Å'), e.getAttribute('DaTa-Å')].join('|'));
      var host = document.createElement('div'); document.body.appendChild(host);
      var h = document.createElementNS(H, 'div'), upper = document.createElementNS(H, 'DIV');
      var svg = document.createElementNS(S, 's:Thing'); host.appendChild(h); host.appendChild(upper); host.appendChild(svg);
      var live = host.getElementsByTagName('DIV');
      console.log([live.length, host.getElementsByTagName('s:Thing').length, host.getElementsByTagName('s:thing').length].join('|'));
      xml.documentElement.appendChild(host);
      console.log([live.length, live[0] === h, host.getElementsByTagName('div')[0] === h, host.getElementsByTagName('DIV')[0] === upper].join('|'));
    "#), vec!["|http://www.w3.org/1999/xhtml|http://www.w3.org/1999/xhtml|DiV", "one|two|false", "two|true", "|", "1|1|0", "1|true|true|true"]);
}

macro_rules! per_backend {
    ($body:ident, $boa:ident, $nova:ident) => {
        #[test]
        fn $boa() {
            $body::<script_engine_boa::BoaEngine>();
        }

        #[cfg(not(target_arch = "wasm32"))]
        #[test]
        fn $nova() {
            $body::<script_engine_nova::NovaEngine>();
        }
    };
}

per_backend!(
    tag_name_folds_only_html_in_html_document,
    tag_name_html_document_on_boa,
    tag_name_html_document_on_nova
);
per_backend!(
    tag_name_follows_the_node_document,
    tag_name_node_document_on_boa,
    tag_name_node_document_on_nova
);
per_backend!(
    custom_element_names_are_case_sensitive,
    custom_element_case_on_boa,
    custom_element_case_on_nova
);
per_backend!(
    custom_element_definitions_do_not_fold,
    custom_element_define_case_on_boa,
    custom_element_define_case_on_nova
);
per_backend!(
    window_and_document_are_unforgeable,
    unforgeable_globals_on_boa,
    unforgeable_globals_on_nova
);
per_backend!(
    self_is_replaceable_on_window,
    replaceable_self_on_boa,
    replaceable_self_on_nova
);

per_backend!(namespace_attributes_and_live_tag_queries, namespace_attributes_queries_on_boa, namespace_attributes_queries_on_nova);
