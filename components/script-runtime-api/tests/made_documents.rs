//! Documents that a script makes, and what the basic methods of nodes ask for.

use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const SETUP: &str = "
    document.appendChild(document.createElement('html')).appendChild(document.createElement('body'));
    var made = document.implementation;
    function trial(run) { try { return String(run()); } catch (error) { return error.name; } }
    function refuses(target, names) {
      return names.split(' ').filter(name => trial(() => target[name]()) !== 'TypeError').join();
    }";

fn check<E: ScriptEngine>(cases: &[(&str, &str)]) {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(SETUP).expect("setup");
    for (source, wanted) in cases {
        let value = rt.eval(source).expect(source);
        assert_eq!(
            rt.value_to_string(&value).expect("text"),
            *wanted,
            "{source}"
        );
    }
}

fn documents_are_whole<E: ScriptEngine>() {
    check::<E>(&[
        (
            "var h = made.createHTMLDocument('T'); [h.childNodes.length, h.doctype.name, h.title, h.contentType, h.compatMode].join()",
            "2,html,T,text/html,CSS1Compat",
        ),
        (
            "h.doctype.ownerDocument === h && h instanceof Document && !(h instanceof XMLDocument)",
            "true",
        ),
        (
            "made.createHTMLDocument().head.childNodes.length + made.createHTMLDocument('').head.innerHTML",
            "0<title></title>",
        ),
        (
            "var x = made.createDocument('urn:a', 'p:q', made.createDocumentType('p:q', 'pub', 'sys')); [x.childNodes.length, x.documentElement.prefix, x.doctype.publicId, x.contentType].join()",
            "2,p,pub,application/xml",
        ),
        (
            "x instanceof XMLDocument && x.cloneNode(true) instanceof XMLDocument && x.doctype.ownerDocument === x",
            "true",
        ),
        (
            "[made.createDocument(null, null), made.createDocument(null, ''), made.createDocument(null, undefined)].map(d => d.childNodes.length).join()",
            "0,0,1",
        ),
        (
            "made.createDocument('http://www.w3.org/2000/svg', 'svg').contentType + made.createDocument('http://www.w3.org/1999/xhtml', 'html').contentType",
            "image/svg+xmlapplication/xhtml+xml",
        ),
        (
            "trial(() => made.createDocument(null, 'a:b'))",
            "NamespaceError",
        ),
        (
            "trial(() => made.createDocument(null, 'a', {}))",
            "TypeError",
        ),
        ("trial(() => made.createDocument(null))", "TypeError"),
        (
            "trial(() => made.createDocumentType('a>', '', ''))",
            "InvalidCharacterError",
        ),
        ("trial(() => made.createDocumentType('a', ''))", "TypeError"),
        (
            "made === document.implementation && made !== h.implementation && made.hasFeature() && String(made)",
            "[object DOMImplementation]",
        ),
        (
            "trial(() => new DOMImplementation()) + trial(() => new XMLDocument())",
            "TypeErrorTypeError",
        ),
        (
            "trial(() => document.createElementNS('', 'a:b'))",
            "NamespaceError",
        ),
    ]);
}

fn the_value_of_a_node_can_be_set<E: ScriptEngine>() {
    check::<E>(&[
        (
            "var t = document.createTextNode('a'); t.nodeValue = 'b'; t.data + t.textContent",
            "bb",
        ),
        ("t.nodeValue = null; t.data.length", "0"),
        (
            "t.textContent = 'c'; t.textContent = undefined; t.data.length",
            "0",
        ),
        (
            "var c = document.createComment('a'); c.textContent = 'b'; c.nodeValue",
            "b",
        ),
        (
            "var e = document.createElement('p'); e.setAttribute('k', 'v'); var k = e.getAttributeNode('k'); k.nodeValue = 'w'; e.getAttribute('k')",
            "w",
        ),
        (
            "k.textContent = null; k.nodeValue + '|' + e.getAttribute('k')",
            "|",
        ),
        (
            "e.nodeValue = 'x'; e.nodeValue + '|' + e.textContent",
            "null|",
        ),
        (
            "document.textContent = 'x'; document.nodeValue = 'x'; document.textContent + '|' + document.childNodes.length",
            "null|1",
        ),
        (
            "var d = made.createDocumentType('a', '', ''); d.textContent = 'x'; d.nodeValue = 'x'; String(d.textContent) + d.nodeValue",
            "nullnull",
        ),
        (
            "var log = []; var o = new MutationObserver(r => log.push(...r)); o.observe(t, { characterData: true, characterDataOldValue: true }); t.nodeValue = 'n'; o.takeRecords().map(r => r.type + r.oldValue).join()",
            "characterData",
        ),
    ]);
}

fn missing_and_wrong_arguments_are_refused<E: ScriptEngine>() {
    check::<E>(&[
        (
            "var e = document.createElement('p'), t = document.createTextNode('text'); refuses(e, 'appendChild insertBefore removeChild replaceChild contains isEqualNode isSameNode compareDocumentPosition moveBefore querySelector querySelectorAll matches getElementsByTagName getElementsByClassName getAttribute setAttribute removeAttribute hasAttribute toggleAttribute getAttributeNS setAttributeNS hasAttributeNS removeAttributeNS')",
            "",
        ),
        (
            "refuses(t, 'appendData insertData deleteData replaceData substringData splitText')",
            "",
        ),
        (
            "refuses(document, 'createElement createElementNS createTextNode createComment createProcessingInstruction createAttribute createAttributeNS importNode adoptNode getElementById createTreeWalker createNodeIterator')",
            "",
        ),
        ("document.createElement(undefined).localName", "undefined"),
        (
            "var box = document.createElement('div'), x = document.createElement('em'), y = document.createElement('b'); box.appendChild(x); box.appendChild(y, x); box.lastChild === y",
            "true",
        ),
        (
            "trial(() => e.insertBefore(t)) + e.childNodes.length",
            "TypeError0",
        ),
        (
            "trial(() => e.insertBefore(t, undefined) === t) + e.childNodes.length",
            "true1",
        ),
        (
            "trial(() => e.replaceChild(document.createElement('a'), document.createElement('b')))",
            "NotFoundError",
        ),
        (
            "trial(() => e.replaceChild(e, document.createElement('b')))",
            "HierarchyRequestError",
        ),
        (
            "e.contains(null) + '|' + e.contains(undefined) + '|' + e.isEqualNode(null)",
            "false|false|false",
        ),
        ("trial(() => e.contains({}))", "TypeError"),
        (
            "e.replaceChildren(null, undefined, 7, 'x'); e.childNodes.length + e.textContent",
            "4nullundefined7x",
        ),
        ("trial(() => e.append(Symbol()))", "TypeError"),
    ]);
}

fn prototypes_have_what_the_standard_lists<E: ScriptEngine>() {
    check::<E>(&[
        (
            "[CharacterData, Text, Comment, DocumentFragment, Element, Document, ShadowRoot].filter(I => !Object.hasOwn(I.prototype, 'constructor') || I.prototype.constructor !== I).length",
            "0",
        ),
        (
            "Object.keys(Element.prototype[Symbol.unscopables]).join()",
            "after,append,before,prepend,remove,replaceChildren,replaceWith,slot",
        ),
        (
            "Object.keys(Document.prototype[Symbol.unscopables]).join() + Object.getPrototypeOf(Text.prototype[Symbol.unscopables])",
            "append,prepend,replaceChildrennull",
        ),
        (
            "var one = made.createDocumentType('a', 'b', 'c'); one.isEqualNode(made.createDocumentType('a', 'b', 'c')) + '|' + one.isEqualNode(made.createDocumentType('a', 'b', ''))",
            "true|false",
        ),
        (
            "var pi = data => document.createProcessingInstruction('t', data); pi('a').isEqualNode(pi('a')) + '|' + pi('a').isEqualNode(pi('b'))",
            "true|false",
        ),
        (
            "document.createDocumentFragment().lookupNamespaceURI('xml') + '|' + document.createElement('p').lookupNamespaceURI('xml')",
            "null|http://www.w3.org/XML/1998/namespace",
        ),
    ]);
}

macro_rules! on_both_engines {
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

on_both_engines!(
    documents_are_whole,
    the_value_of_a_node_can_be_set,
    missing_and_wrong_arguments_are_refused,
    prototypes_have_what_the_standard_lists,
);
