// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! DOM host-surface tests. Engine-generic bodies (`*_works<E>`) instantiated
//! per backend (`*_on_boa` / `*_on_nova`); kept in one file for auditability.

use super::*;
use crate::{NoScriptLoader, Runtime};

/// JS builds and mutates a tree through `document`, exercised against any backend:
/// `createElement`/`createTextNode` mint nodes, `appendChild` parents them,
/// `setAttribute` + `textContent` mutate, and `getElementById` finds by id — all
/// landing in the host `ScriptedDom`, with the changes recorded as mutations.
fn dom_construction_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");

    rt.eval(
        "var d = document.createElement('div');\
         d.setAttribute('id', 'main');\
         var t = document.createTextNode('hello');\
         d.appendChild(t);\
         document.appendChild(d);\
         var found = document.getElementById('main');\
         found.textContent = 'world';",
    )
    .expect("dom script");

    {
        let host = rt.host().borrow();
        let dom = &host.dom;

        // The document root has the one <div> we appended.
        let root = dom.document();
        let kids: Vec<_> = dom.dom_children(root).collect();
        assert_eq!(kids.len(), 1, "div appended under document");
        let div = kids[0];

        // The div: a <div> element, id=main, textContent set to 'world'.
        assert_eq!(dom.element_name(div).unwrap().local, LocalName::from("div"));
        assert_eq!(
            dom.attribute(div, &Namespace::from(""), &LocalName::from("id")),
            Some("main"),
            "getElementById found the div and setAttribute stuck",
        );
        // `textContent` replaces the parsed text child with its new value, so
        // script, serialization, and layout observe one document tree.
        let div_kids: Vec<_> = dom.dom_children(div).collect();
        assert_eq!(div_kids.len(), 1);
        assert_eq!(dom.text(div_kids[0]), Some("world"));
    }

    // The structural + attribute changes were recorded for the retained host:
    // setAttribute, two appendChilds, textContent replacement → 4 mutations.
    // (createElement / createTextNode record nothing until parented.)
    let mut muts = Vec::new();
    rt.host().borrow_mut().dom.drain_mutations(&mut muts);
    assert_eq!(muts.len(), 4, "one attr + two inserts + one char-data");
}

/// The read surface, exercised against any backend: `getAttribute` / `tagName` /
/// `textContent` getter return strings, and a miss returns `null`
/// (`getAttribute` on an absent attr, `getElementById` with no match).
fn dom_read_surface_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");

    rt.eval(
        "var d = document.createElement('div');\
         d.setAttribute('id', 'main');\
         d.textContent = 'hello';\
         document.appendChild(d);\
         var el = document.getElementById('main');\
         console.log(el.getAttribute('id'));\
         console.log(el.tagName);\
         console.log(el.textContent);\
         console.log(String(el.getAttribute('nope')));\
         console.log(String(document.getElementById('nope')));",
    )
    .expect("read script");

    assert_eq!(
        rt.host().borrow().console,
        vec!["main", "DIV", "hello", "null", "null"],
    );
}

/// Reflector identity, exercised against any backend: two lookups of the same
/// node are `===` (canonical reflector + wrapper cache), distinct nodes are not,
/// and `document` is stable.
fn dom_identity_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");

    rt.eval(
        "var d = document.createElement('div');\
         d.setAttribute('id', 'main');\
         document.appendChild(d);\
         console.log(String(document.getElementById('main') === document.getElementById('main')));\
         console.log(String(document.getElementById('main') === d));\
         console.log(String(document.createElement('div') === document.createElement('div')));\
         console.log(String(document === document));",
    )
    .expect("identity script");

    // same node: ===; created === found-by-id; two fresh elements: not ===; doc stable.
    assert_eq!(
        rt.host().borrow().console,
        vec!["true", "true", "false", "true"]
    );
}

/// Prototype dispatch, exercised against any backend: methods live on
/// `Node.prototype` (shared, not per-object closures), `instanceof` works, the
/// `Document : Node` chain holds, and `parentNode` walks the real tree.
fn dom_prototype_dispatch_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");

    rt.eval(
        "var d = document.createElement('div');\
         var e = document.createElement('span');\
         document.appendChild(d);\
         console.log(String(d instanceof Node));\
         console.log(String(document instanceof Document));\
         console.log(String(document instanceof Node));\
         console.log(String(d.appendChild === e.appendChild));\
         console.log(String(d.parentNode === document));",
    )
    .expect("prototype script");

    // element is a Node; document is a Document and a Node; the method is shared
    // (same prototype function); parentNode walks back to the document.
    assert_eq!(
        rt.host().borrow().console,
        vec!["true", "true", "true", "true", "true"]
    );
}

/// `load_dom`, against any backend: a parsed source document becomes the live
/// DOM, so script sees `document.body`, `getElementById`, and tag queries over
/// the pre-existing tree.
fn load_dom_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    let src = StaticDocument::parse(
        "<html><head></head><body><div id='main'><p>hi</p></div></body></html>",
    );
    rt.load_dom(&src);

    rt.eval(
        "console.log(document.body ? document.body.tagName : 'no-body');\
         console.log(document.documentElement ? document.documentElement.tagName : 'no-root');\
         var m = document.getElementById('main');\
         console.log(m ? m.tagName : 'not-found');\
         console.log(String(main === m));\
         console.log(String(document.getElementsByTagName('p').length));",
    )
    .expect("query script");

    assert_eq!(
        rt.host().borrow().console,
        vec!["BODY", "HTML", "DIV", "true", "1"]
    );
}

/// Regression probe for the dom/events corpus: a self-closing
/// `<input id=target type=hidden/>` in the loaded body must be queryable by
/// `getElementById` and usable as an EventTarget (the shape of
/// `Event-defaultPrevented-after-dispatch`, which failed with "cannot convert
/// null to object" when the input wasn't found).
fn load_dom_finds_self_closing_input<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    let src = StaticDocument::parse(
        "<html><body><div id=log></div><input id=\"target\" type=\"hidden\" value=\"\"/></body></html>",
    );
    rt.load_dom(&src);
    rt.eval(
        "var t = document.getElementById('target');\
         console.log(t ? t.tagName : 'NULL');\
         if (t) {\
           t.addEventListener('foo', function(e){ e.preventDefault(); });\
           var ev = document.createEvent('Event');\
           ev.initEvent('foo', true, true);\
           t.dispatchEvent(ev);\
           console.log('prevented:' + ev.defaultPrevented);\
           console.log('src:' + (ev.srcElement === t));\
         }",
    )
    .expect("input query script");
    assert_eq!(
        rt.host().borrow().console,
        vec!["INPUT", "prevented:true", "src:true"]
    );
}

/// Probe for the Event-dispatch-bubble-canceled shape: the test builds
/// `[window, document, html, body, table, tbody, tr, td]` and calls
/// addEventListener on each — failing with "cannot convert null to object"
/// if any is null. Pins which of window / documentElement / body / a
/// table-descendant is missing.
fn event_target_chain_resolves<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><table id=t style=\"display:none\"><tbody id=tb>\
         <tr id=r><td id=td>x</td></tr></tbody></table></body></html>",
    ));
    rt.eval(
        "function tag(n){ return n ? n.tagName : 'NULL'; }\
         console.log('win:' + (window ? 'ok' : 'NULL'));\
         console.log('doc:' + (document ? 'ok' : 'NULL'));\
         console.log('html:' + tag(document.documentElement));\
         console.log('body:' + tag(document.body));\
         console.log('table:' + tag(document.getElementById('t')));\
         console.log('tbody:' + tag(document.getElementById('tb')));\
         console.log('tr:' + tag(document.getElementById('r')));\
         console.log('td:' + tag(document.getElementById('td')));",
    )
    .expect("chain probe");
    // Whatever resolves vs NULL tells us the gap; assert the ones we expect to
    // work today and surface the rest.
    let log = rt.host().borrow().console.clone();
    assert_eq!(log[0], "win:ok", "window is an EventTarget");
    assert_eq!(log[1], "doc:ok");
    assert_eq!(log[2], "html:HTML", "documentElement resolves");
    assert_eq!(log[3], "body:BODY", "body resolves");
    assert_eq!(log[4], "table:TABLE", "table resolves (display:none kept)");
    assert_eq!(log[5], "tbody:TBODY", "tbody resolves");
    assert_eq!(log[6], "tr:TR", "tr resolves");
    assert_eq!(log[7], "td:TD", "td resolves");
}

#[test]
fn event_target_chain_resolves_on_boa() {
    event_target_chain_resolves::<script_engine_boa::BoaEngine>();
}

/// Minimal repro of Event-dispatch-bubble-canceled: register a listener on
/// window + a target via the bool-capture form, set cancelBubble before
/// dispatch, and confirm propagation is halted (window's listener does not
/// fire) without throwing.
fn cancel_bubble_before_dispatch<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id=d>x</div></body></html>",
    ));
    rt.eval(
        "var fired = [];\
         var d = document.getElementById('d');\
         function h(e){ fired.push(e.currentTarget === window ? 'window' : 'node'); }\
         window.addEventListener('foo', h, true);\
         window.addEventListener('foo', h, false);\
         d.addEventListener('foo', h, true);\
         d.addEventListener('foo', h, false);\
         var evt = document.createEvent('Event');\
         evt.initEvent('foo', true, true);\
         evt.cancelBubble = true;\
         d.dispatchEvent(evt);\
         console.log('fired:' + fired.join(','));",
    )
    .expect("cancel-bubble repro");
    // cancelBubble=true before dispatch stops propagation: the capture walk
    // from window down is halted, so at most the target's own listeners run
    // (the spec stops *after* the current target). Key point: no throw, and
    // window (an ancestor) is not reached.
    let log = rt.host().borrow().console.clone();
    assert!(
        !log[0].contains("window"),
        "cancelBubble before dispatch must not reach window (got {})",
        log[0]
    );
}

#[test]
fn cancel_bubble_before_dispatch_on_boa() {
    cancel_bubble_before_dispatch::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn event_target_chain_resolves_on_nova() {
    event_target_chain_resolves::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn cancel_bubble_before_dispatch_on_nova() {
    cancel_bubble_before_dispatch::<script_engine_nova::NovaEngine>();
}

/// The Element surface, against any backend: prototype split (`instanceof
/// Element`, `nodeType`), attribute methods (`hasAttribute` / `removeAttribute`
/// / `toggleAttribute`), reflection (`id` / `className`), `classList`, and
/// `querySelector` / `querySelectorAll` / `matches` over a loaded tree.
fn dom_element_surface_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='a' class='x y'><p class='x'>hi</p><span></span></div></body></html>",
    ));

    rt.eval(
        "var div = document.getElementById('a');\
         console.log(String(div instanceof Element));\
         console.log(String(div.nodeType));\
         console.log(div.id + ',' + div.className);\
         console.log(String(div.hasAttribute('class')) + ',' + String(div.hasAttribute('nope')));\
         div.classList.add('z'); div.classList.remove('y');\
         console.log(div.className + ',' + String(div.classList.contains('x')) + ',' + String(div.classList.length));\
         div.toggleAttribute('hidden');\
         console.log(String(div.hasAttribute('hidden')));\
         console.log(String(document.querySelectorAll('.x').length));\
         console.log(document.querySelector('div > p').textContent);\
         console.log(String(div.querySelectorAll('span').length));\
         console.log(String(document.querySelector('p').matches('.x')));",
    )
    .expect("element script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true",       // div instanceof Element
            "1",          // nodeType ELEMENT_NODE
            "a,x y",      // id, className
            "true,false", // hasAttribute
            "x z,true,2", // className after add('z')/remove('y'); classList has x; length 2
            "true",       // toggleAttribute added 'hidden'
            "2",          // .x matches div + p
            "hi",         // div > p textContent
            "1",          // div's span descendants
            "true",       // p matches .x
        ],
    );
}

#[test]
fn dom_construction_on_boa() {
    dom_construction_works::<script_engine_boa::BoaEngine>();
}

/// Node/Element traversal + mutation, against any backend: child/sibling
/// navigation (incl. element-filtered), `nodeName`/`nodeValue`, `childNodes`,
/// `removeChild` / `insertBefore` / `replaceChild`, and the ChildNode mixin.
fn dom_traversal_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='p'>text<span id='a'></span><span id='b'></span></div></body></html>",
    ));

    rt.eval(
        "function ids(c){ var o=[]; for (var i=0;i<c.length;i++) o.push(c[i].id); return o.join(','); }\
         var p = document.getElementById('p');\
         console.log(String(p.childNodes.length));\
         console.log(p.firstChild.nodeName + ',' + p.firstChild.nodeValue);\
         console.log(String(p.childElementCount));\
         console.log(p.firstElementChild.id + ',' + p.lastElementChild.id);\
         var a = document.getElementById('a');\
         console.log(a.nextElementSibling.id + ',' + String(a.previousElementSibling));\
         var c = document.createElement('span'); c.id = 'c';\
         p.insertBefore(c, document.getElementById('b'));\
         console.log(ids(p.children));\
         p.removeChild(a);\
         console.log(ids(p.children));\
         var d = document.createElement('span'); d.id = 'd'; c.after(d);\
         console.log(ids(p.children));\
         d.remove();\
         console.log(ids(p.children));\
         console.log(String(p.contains(c)) + ',' + String(p.contains(a)));",
    )
    .expect("traversal script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "3",          // childNodes: text + span#a + span#b
            "#text,text", // firstChild nodeName/nodeValue
            "2",          // childElementCount (two spans)
            "a,b",        // first/last element child ids
            "b,null",     // a.nextElementSibling=b, previousElementSibling=null
            "a,c,b",      // after insertBefore(c, b)
            "c,b",        // after removeChild(a)
            "c,d,b",      // after c.after(d)
            "c,b",        // after d.remove()
            "true,false", // contains c (yes), a (removed, no)
        ],
    );
}

#[test]
fn dom_element_surface_on_boa() {
    dom_element_surface_works::<script_engine_boa::BoaEngine>();
}

#[test]
fn validation_pseudo_classes_match_in_js_selectors_on_boa() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<script_engine_boa::BoaEngine>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><form><fieldset><input id=required required></fieldset></form></body></html>",
    ));
    rt.eval(
        "console.log(String(document.querySelector('input:invalid') !== null));\
         console.log(String(document.querySelector('form:invalid') !== null));\
         console.log(String(document.querySelector('fieldset:invalid') !== null));\
         console.log(String(document.querySelector('input:user-invalid') === null));\
         console.log(String(document.querySelector('input:valid') === null));\
         var detached = document.createElement('form');\
         var detachedField = document.createElement('input'); detachedField.required = true; detached.appendChild(detachedField);\
         console.log(String(detached.matches(':invalid')));",
    )
    .expect("validation selectors");
    assert_eq!(
        rt.host().borrow().console,
        ["true", "true", "true", "true", "true", "true"]
    );
}

fn reflected_form_autocomplete_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      var e = document.createElement('form');
      function check(ok, label) { if (!ok) throw new Error('form.autocomplete: '+label); }
      check(e.autocomplete === 'on', 'missing');
      [['on','on'], ['OFF','off'], ['On','on'], ['', 'on'], ['invalid','on'],
       [' off ','on'], ['oﬀ','on']].forEach(function(x) {
        e.setAttribute('autocomplete', x[0]);
        check(e.autocomplete === x[1], 'attribute '+x[0]+' got '+e.autocomplete);
        check(e.getAttribute('autocomplete') === x[0], 'attribute preserved');
      });
      e.autocomplete = 'OfF';
      check(e.autocomplete === 'off' && e.getAttribute('autocomplete') === 'OfF', 'setter');
      e.autocomplete = null;
      check(e.autocomplete === 'on' && e.getAttribute('autocomplete') === 'null', 'DOMString null');
      e.autocomplete = {toString: function() { return 'OFF'; }};
      check(e.autocomplete === 'off' && e.getAttribute('autocomplete') === 'OFF', 'DOMString object');
      var threw = false; try { e.autocomplete = Symbol('x'); } catch (err) { threw = err instanceof TypeError; }
      check(threw && e.getAttribute('autocomplete') === 'OFF', 'DOMString Symbol');
      e.removeAttribute('autocomplete'); check(e.autocomplete === 'on', 'removed');
    "#).expect("form autocomplete reflection");
}

#[test]
fn reflected_form_autocomplete_on_boa() {
    reflected_form_autocomplete_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_form_autocomplete_on_nova() {
    reflected_form_autocomplete_work::<script_engine_nova::NovaEngine>();
}

fn reflected_form_methods_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      [['form','method','get'], ['input','formMethod',''], ['button','formMethod','']].forEach(function(c) {
        var e = document.createElement(c[0]), p = c[1], a = p.toLowerCase();
        function check(ok, label) { if (!ok) throw new Error(c[0]+'.'+p+': '+label); }
        check(e[p] === c[2], 'missing');
        [['get','get'], ['PoSt','post'], ['DIALOG','dialog'], ['', 'get'],
         ['invalid','get'], [' post ','get'], ['Ket','get']].forEach(function(x) {
          e.setAttribute(a, x[0]);
          check(e[p] === x[1], 'attribute '+x[0]+' got '+e[p]);
          check(e.getAttribute(a) === x[0], 'attribute preserved');
        });
        e[p] = 'PoSt'; check(e[p] === 'post' && e.getAttribute(a) === 'PoSt', 'setter');
        e[p] = null; check(e[p] === 'get' && e.getAttribute(a) === 'null', 'DOMString null');
        e[p] = { toString: function() { return 'DIALOG'; } };
        check(e[p] === 'dialog' && e.getAttribute(a) === 'DIALOG', 'DOMString object');
        var threw = false; try { e[p] = Symbol('x'); } catch (err) { threw = err instanceof TypeError; }
        check(threw && e.getAttribute(a) === 'DIALOG', 'DOMString Symbol');
        e.removeAttribute(a); check(e[p] === c[2], 'removed');
      });
    "#).expect("form method reflection");
}

#[test]
fn reflected_form_methods_on_boa() {
    reflected_form_methods_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_form_methods_on_nova() {
    reflected_form_methods_work::<script_engine_nova::NovaEngine>();
}

fn reflected_form_encodings_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      var fallback = 'application/x-www-form-urlencoded';
      [['form','enctype','enctype',fallback], ['form','encoding','enctype',fallback],
       ['input','formEnctype','formenctype',''], ['button','formEnctype','formenctype','']].forEach(function(c) {
        var e = document.createElement(c[0]), p = c[1], a = c[2];
        function check(ok, label) { if (!ok) throw new Error(c[0]+'.'+p+': '+label); }
        check(e[p] === c[3], 'missing');
        [['APPLICATION/X-WWW-FORM-URLENCODED',fallback], ['MultiPart/Form-Data','multipart/form-data'],
         ['TEXT/PLAIN','text/plain'], ['',fallback], ['invalid',fallback], [' text/plain ',fallback]].forEach(function(x) {
          e.setAttribute(a, x[0]); check(e[p] === x[1], 'attribute '+x[0]+' got '+e[p]);
          check(e.getAttribute(a) === x[0], 'attribute preserved');
        });
        e[p] = 'TeXt/PlAiN'; check(e[p] === 'text/plain' && e.getAttribute(a) === 'TeXt/PlAiN', 'setter');
        if (c[0] === 'form') {
          check(e.enctype === 'text/plain' && e.encoding === 'text/plain' && !e.hasAttribute('encoding'), 'alias');
        }
        e[p] = null; check(e[p] === fallback && e.getAttribute(a) === 'null', 'DOMString null');
        e[p] = { toString: function() { return 'MULTIPART/FORM-DATA'; } };
        check(e[p] === 'multipart/form-data' && e.getAttribute(a) === 'MULTIPART/FORM-DATA', 'DOMString object');
        var threw = false; try { e[p] = Symbol('x'); } catch (err) { threw = err instanceof TypeError; }
        check(threw && e.getAttribute(a) === 'MULTIPART/FORM-DATA', 'DOMString Symbol');
        e.removeAttribute(a); check(e[p] === c[3], 'removed');
      });
    "#).expect("form encoding reflection");
}

#[test]
fn reflected_form_encodings_on_boa() {
    reflected_form_encodings_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_form_encodings_on_nova() {
    reflected_form_encodings_work::<script_engine_nova::NovaEngine>();
}

fn reflected_ranges_work<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));
    rt.eval(r#"
      var cases = [['div','headingOffset',0,8,0], ['col','span',1,1000,1],
                   ['colgroup','span',1,1000,1], ['td','colSpan',1,1000,1],
                   ['td','rowSpan',0,65534,1]];
      cases.forEach(function(c) {
        var e = document.createElement(c[0]), p = c[1], a = p.toLowerCase();
        function check(ok, label) { if (!ok) throw new Error(c[0]+'.'+p+': '+label); }
        check(e[p] === c[4], 'missing');
        [['bad',c[4]], ['0',c[2]], ['+2',2], ['-0',c[2]], ['-1',c[4]],
         [String(c[2]),c[2]], [String(c[3]),c[3]], [String(c[3]+1),c[3]], ['2147483648',c[3]],
         ['9999999999999999999999999999999999999999',c[3]]].forEach(function(x) {
          e.setAttribute(a,x[0]); check(e[p] === x[1], 'get '+x[0]+' got '+e[p]);
          check(e.getAttribute(a) === x[0], 'raw '+x[0]);
        });
        e[p] = 0; check(e.getAttribute(a) === '0' && e[p] === c[2], 'setter zero');
        e[p] = c[3]+1; check(e.getAttribute(a) === String(c[3]+1) && e[p] === c[3], 'setter above range');
        e[p] = -1; check(e.getAttribute(a) === String(c[4]), 'setter negative fallback');
        e[p] = 4294967297; check(e.getAttribute(a) === '1', 'setter modulo');
        e[p] = 2147483648; check(e.getAttribute(a) === String(c[4]), 'setter overflow fallback');
      });
    "#).expect("range reflection");
}

#[test]
fn reflected_ranges_on_boa() {
    reflected_ranges_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_ranges_on_nova() {
    reflected_ranges_work::<script_engine_nova::NovaEngine>();
}

fn reflected_positive_fallback_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      [['cols',20], ['rows',2]].forEach(function(c) {
        var e = document.createElement('textarea'), p = c[0], fallback = c[1];
        function check(ok, label) { if (!ok) throw new Error(p + ': ' + label); }
        check(e instanceof HTMLTextAreaElement && e[p] === fallback, 'identity and missing');
        [['bad',fallback], ['',fallback], ['0',fallback], ['-0',fallback], ['-1',fallback],
         ['+1',1], ['  2x',2], ['2147483647',2147483647], ['2147483648',fallback],
         ['99999999999999999999999999999999999999',fallback]].forEach(function(x) {
          e.setAttribute(p,x[0]); check(e[p] === x[1], 'get ' + x[0] + ' got ' + e[p]);
          check(e.getAttribute(p) === x[0], 'raw ' + x[0]);
        });
        [[0,fallback], [-1,fallback], [1,1], [2147483647,2147483647],
         [2147483648,fallback], [4294967296,fallback], [4294967297,1], [-4294967295,1],
         [1.9,1], [NaN,fallback]].forEach(function(x) {
          e[p] = x[0]; check(e.getAttribute(p) === String(x[1]) && e[p] === x[1], 'set ' + x[0]);
        });
      });
    "#).expect("positive fallback reflection");
}

#[test]
fn reflected_positive_fallback_on_boa() {
    reflected_positive_fallback_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_positive_fallback_on_nova() {
    reflected_positive_fallback_work::<script_engine_nova::NovaEngine>();
}

fn input_type_ascii_matching<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
        var input = document.createElement('input');
        function check(condition, message) { if (!condition) throw new Error(message); }
        check(input.type === 'text' && input.getAttribute('type') === null, 'missing');
        input.type = 'ChEcKbOx';
        check(input.type === 'checkbox' && input.getAttribute('type') === 'ChEcKbOx', 'mixed ASCII setter');
        input.setAttribute('type', 'DaTeTiMe-LoCaL');
        check(input.type === 'datetime-local' && input.getAttribute('type') === 'DaTeTiMe-LoCaL', 'mixed ASCII attribute');
        input.setAttribute('type', 'WEE\u212A');
        check(input.type === 'text' && input.getAttribute('type') === 'WEE\u212A', 'Kelvin sign');
        input.type = 'chec\u212Abox';
        check(input.type === 'text' && input.getAttribute('type') === 'chec\u212Abox', 'Kelvin sign setter');
        input.type = 'unknown';
        check(input.type === 'text' && input.getAttribute('type') === 'unknown', 'invalid setter');
        input.setAttribute('type', '');
        check(input.type === 'text' && input.getAttribute('type') === '', 'empty');
    "#).expect("input type reflection");
}

#[test]
fn input_type_ascii_matching_on_boa() {
    input_type_ascii_matching::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn input_type_ascii_matching_on_nova() {
    input_type_ascii_matching::<script_engine_nova::NovaEngine>();
}

fn reflected_input_size_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      var e = document.createElement('input');
      function check(ok, label) { if (!ok) throw new Error('input.size: ' + label); }
      check(e.size === 20 && !e.hasAttribute('size'), 'missing default');
      [['',20], ['bad',20], ['0',20], ['-0',20], ['-1',20], ['+1',1],
       ['  2x',2], ['2147483647',2147483647], ['2147483648',20],
       ['99999999999999999999999999999999999999',20]].forEach(function(x) {
        e.setAttribute('size', x[0]); check(e.size === x[1], 'get ' + x[0]);
        check(e.getAttribute('size') === x[0], 'preserve raw ' + x[0]);
      });
      [[1,1], [2147483647,2147483647], [2147483648,20], [-1,20],
       [4294967297,1], [-4294967295,1], [1.9,1]].forEach(function(x) {
        e.size = x[0]; check(e.size === x[1] && e.getAttribute('size') === String(x[1]), 'set ' + x[0]);
      });
      [0, 4294967296, NaN].forEach(function(x) {
        e.setAttribute('size', '7'); var name = '';
        try { e.size = x; } catch (err) { name = err.name; }
        check(name === 'IndexSizeError' && e.getAttribute('size') === '7', 'zero conversion ' + x);
      });
      e.setAttribute('size', '7'); var bigintError = false;
      try { e.size = BigInt(1); } catch (err) { bigintError = err instanceof TypeError; }
      check(bigintError && e.getAttribute('size') === '7', 'BigInt rejection');
    "#).expect("input size reflection");
}

#[test]
fn reflected_input_size_on_boa() {
    reflected_input_size_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_input_size_on_nova() {
    reflected_input_size_work::<script_engine_nova::NovaEngine>();
}

fn input_dimensions_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      var e = document.createElement('input');
      function check(ok, label) { if (!ok) throw new Error('input dimensions: ' + label); }
      e.type = 'image';
      check(e.width === 0 && e.height === 0, 'image missing defaults');
      Object.defineProperty(e, 'type', {value: 'text', configurable: true});
      e.setAttribute('width', '9'); check(e.width === 9, 'actual type state');
      delete e.type; e.removeAttribute('width');
      e.type = 'text';
      ['width', 'height'].forEach(function(prop) {
        check(e[prop] === 0 && !e.hasAttribute(prop), prop + ' missing');
        e.setAttribute(prop, '37');
        check(e[prop] === 0, prop + ' non-image state');
        e.type = 'image';
        [['',0], ['bad',0], ['-1',0], ['-0',0], ['+12',12], ['  42x',42],
         ['2147483647',2147483647], ['2147483648',2147483648],
         ['4294967295',4294967295], ['4294967296',0]].forEach(function(x) {
          e.setAttribute(prop, x[0]); check(e[prop] === x[1], prop + ' get ' + x[0]);
        });
        [[0,0], [7,7], [2147483647,2147483647], [2147483648,0],
         [-1,0], [4294967297,1], [1.9,1]].forEach(function(x) {
          e[prop] = x[0];
          check(e.getAttribute(prop) === String(x[1]) && e[prop] === x[1], prop + ' set ' + x[0]);
        });
        var rejected = false;
        try { e[prop] = BigInt(1); } catch (err) { rejected = err instanceof TypeError; }
        check(rejected && e.getAttribute(prop) === '1', prop + ' BigInt rejection');
        e.type = 'text';
      });
    "#).expect("input dimensions");
}

#[test]
fn input_dimensions_on_boa() {
    input_dimensions_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn input_dimensions_on_nova() {
    input_dimensions_work::<script_engine_nova::NovaEngine>();
}

fn reflected_select_size_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      var e = document.createElement('select');
      function check(ok, label) { if (!ok) throw new Error('select.size: ' + label); }
      check(e.size === 0 && !e.hasAttribute('size'), 'missing default');
      e.multiple = true; check(e.size === 0 && !e.hasAttribute('size'), 'multiple missing default');
      [['',0], ['bad',0], ['-1',0], ['-0',0], ['+1',1], ['  +12xyz',12],
       ['2147483647',2147483647], ['2147483648',0],
       ['999999999999999999999999999999999999',0]].forEach(function(x) {
        e.setAttribute('size', x[0]); check(e.size === x[1], 'get ' + x[0]);
        check(e.getAttribute('size') === x[0], 'preserve raw ' + x[0]);
      });
      [[0,0], [1,1], [2147483647,2147483647], [2147483648,0], [-1,0],
       [4294967296,0], [4294967297,1], [-4294967295,1], [1.9,1], [NaN,0]].forEach(function(x) {
        e.size = x[0]; check(e.size === x[1] && e.getAttribute('size') === String(x[1]), 'set ' + x[0]);
      });
      e.setAttribute('size', '7'); var bigintError = false;
      try { e.size = BigInt(1); } catch (err) { bigintError = err instanceof TypeError; }
      check(bigintError && e.getAttribute('size') === '7', 'BigInt rejection');
    "#).expect("select size reflection");
}

#[test]
fn reflected_select_size_on_boa() {
    reflected_select_size_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_select_size_on_nova() {
    reflected_select_size_work::<script_engine_nova::NovaEngine>();
}

fn reflected_nonnegative_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      ['input', 'textarea'].forEach(function(tag) {
        ['maxLength', 'minLength'].forEach(function(prop) {
          var e = document.createElement(tag), attr = prop.toLowerCase();
          function check(ok, label) { if (!ok) throw new Error(tag + '.' + prop + ': ' + label); }
          check(e[prop] === -1, 'missing');
          [['',-1], ['bad',-1], ['-1',-1], ['-0',0], ['+0',0], ['  +12xyz',12],
           ['2147483647',2147483647], ['2147483648',-1],
           ['999999999999999999999999999999999999999999',-1]].forEach(function(x) {
            e.setAttribute(attr, x[0]);
            check(e[prop] === x[1] && e.getAttribute(attr) === x[0], 'raw ' + x[0]);
          });
          [[0,0], [1.9,1], [2147483647,2147483647], [4294967296,0],
           [4294967297,1], [-4294967295,1], [NaN,0], [Infinity,0]].forEach(function(x) {
            e[prop] = x[0];
            check(e[prop] === x[1] && e.getAttribute(attr) === String(x[1]), 'set ' + x[0]);
          });
          [-1, 2147483648, 4294967295].forEach(function(v) {
            e.setAttribute(attr, 'preserved');
            var name = ''; try { e[prop] = v; } catch (err) { name = err.name; }
            check(name === 'IndexSizeError' && e.getAttribute(attr) === 'preserved', 'reject ' + v);
          });
          var typeError = false;
          try { e[prop] = BigInt(1); } catch (err) { typeError = err instanceof TypeError; }
          check(typeError && e.getAttribute(attr) === 'preserved', 'BigInt conversion');
        });
      });
    "#).expect("nonnegative reflection");
}

#[test]
fn reflected_nonnegative_on_boa() {
    reflected_nonnegative_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_nonnegative_on_nova() {
    reflected_nonnegative_work::<script_engine_nova::NovaEngine>();
}

fn reflected_positive_double_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      var e = document.createElement('progress');
      function check(ok, label) { if (!ok) throw new Error('progress.max: ' + label); }
      check(e instanceof HTMLProgressElement && e.max === 1, 'missing');
      [['',1], ['bad',1], ['0',1], ['-0',1], ['-2',1], ['Infinity',1],
       ['1e999',1], ['1e-999',1], ['\v2',1], ['\u00a02',1],
       ['\t\n\f\r 2',2], ['+2.5tail',2.5], [' .5e+2x',50],
       ['2e+',2], ['2.e2',200], ['5e-324',5e-324], ['1.7976931348623157e308',1.7976931348623157e308]].forEach(function(x) {
        e.setAttribute('max', x[0]);
        check(e.max === x[1] && e.getAttribute('max') === x[0], 'get ' + x[0] + ' got ' + e.max);
      });
      [[2.5,'2.5'], ['3.25','3.25'], [true,'1'], [5e-324,'5e-324']].forEach(function(x) {
        e.max = x[0]; check(e.getAttribute('max') === x[1] && e.max === Number(x[0]), 'set ' + x[0]);
      });
      [0, -0, -2, null, false].forEach(function(v) {
        e.setAttribute('max', 'preserved'); e.max = v;
        check(e.getAttribute('max') === 'preserved', 'ignore ' + v);
      });
      [NaN, Infinity, -Infinity, BigInt(1), Symbol()].forEach(function(v) {
        e.setAttribute('max', 'preserved'); var typeError = false;
        try { e.max = v; } catch (err) { typeError = err instanceof TypeError; }
        check(typeError && e.getAttribute('max') === 'preserved', 'reject ' + String(v));
      });
    "#).expect("positive double reflection");
}

#[test]
fn reflected_positive_double_on_boa() {
    reflected_positive_double_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_positive_double_on_nova() {
    reflected_positive_double_work::<script_engine_nova::NovaEngine>();
}

fn meter_reflection_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      var e = document.createElement('meter');
      function check(ok, label) { if (!ok) throw new Error('meter: ' + label); }
      check(e.min === 0 && e.max === 1 && e.value === 0 && e.low === 0 && e.high === 1 && e.optimum === 0.5, 'defaults');
      e.min = 2; e.max = 10; e.value = 20; e.low = 8; e.high = 3; e.optimum = -5;
      check(e.value === 10 && e.low === 8 && e.high === 8 && e.optimum === 2, 'clamping');
      check(e.getAttribute('value') === '20' && e.getAttribute('high') === '3' && e.getAttribute('optimum') === '-5', 'setter stores raw');
      e.low = 4; e.max = 30;
      check(e.value === 20 && e.high === 4 && e.optimum === 2, 'mutation recalculates');
      e.setAttribute('min', '  -4tail'); e.setAttribute('max', 'bad');
      e.removeAttribute('low'); e.removeAttribute('high'); e.removeAttribute('optimum'); e.removeAttribute('value');
      check(e.min === -4 && e.max === 1 && e.value === 0 && e.low === -4 && e.high === 1 && e.optimum === -1.5, 'parsing and defaults');
      check(e.getAttribute('min') === '  -4tail', 'getter preserves raw');
      e.min = 1e308; e.max = 1.6e308;
      check(e.optimum === 1.3e308, 'large midpoint');
      e.min = 5e-324; e.max = 1e-323;
      check(e.optimum === 1e-323, 'subnormal midpoint');
      e.min = -1e308; e.max = 1e308;
      check(e.optimum === 0, 'opposite midpoint');
      ['value','min','max','low','high','optimum'].forEach(function(p) {
        e[p] = -2.5; check(e.getAttribute(p) === '-2.5', p + ' finite setter');
        [NaN, Infinity, -Infinity, BigInt(1), Symbol()].forEach(function(v) {
          e.setAttribute(p, 'preserved'); var threw = false;
          try { e[p] = v; } catch (err) { threw = err instanceof TypeError; }
          check(threw && e.getAttribute(p) === 'preserved', p + ' invalid setter');
        });
      });
    "#).expect("meter reflection");
}

#[test]
fn meter_reflection_on_boa() {
    meter_reflection_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn meter_reflection_on_nova() {
    meter_reflection_work::<script_engine_nova::NovaEngine>();
}

fn reflected_null_and_signed_zero<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        r#"
        var table = document.createElement('table');
        table.bgColor = null;
        if (table.bgColor !== '' || table.getAttribute('bgcolor') !== '') {
          throw new Error('annotated DOMString must store an empty attribute');
        }
        table.bgColor = undefined;
        if (table.bgColor !== 'undefined') throw new Error('undefined must be stringified');
        table.title = null;
        if (table.title !== 'null') throw new Error('ordinary DOMString must stringify null');
        table.setAttribute('bgcolor', 'null');
        if (table.bgColor !== 'null') throw new Error('raw content attribute must remain a string');

        table.setAttribute('tabindex', '-0');
        if (!Object.is(table.tabIndex, 0) || table.getAttribute('tabindex') !== '-0') {
          throw new Error('signed reflection must expose positive zero');
        }
        table.setAttribute('tabindex', '-2');
        if (table.tabIndex !== -2) throw new Error('signed reflection must preserve negative integers');
        "#,
    )
    .expect("null and signed zero reflection");
}

#[test]
fn reflected_null_and_signed_zero_on_boa() {
    reflected_null_and_signed_zero::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reflected_null_and_signed_zero_on_nova() {
    reflected_null_and_signed_zero::<script_engine_nova::NovaEngine>();
}

/// Reflected IDL attributes + namespace getters + createElementNS + tree
/// walker + document.title, against any backend.
fn dom_reflection_ns_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><head><title>  Hi   there </title></head><body><a id='x'></a></body></html>",
    ));

    rt.eval(
        "var a = document.getElementById('x');\
         console.log(typeof a.title + ',' + typeof a.hidden + ',' + typeof a.tabIndex);\
         a.title = 'T'; console.log(a.title + ',' + a.getAttribute('title'));\
         a.hidden = true; console.log(String(a.hidden) + ',' + String(a.hasAttribute('hidden')));\
         a.hidden = false; console.log(String(a.hidden));\
         a.tabIndex = 3; console.log(String(a.tabIndex));\
         console.log(a.localName + ',' + a.namespaceURI + ',' + a.tagName);\
         var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg:rect');\
         console.log(svg.localName + ',' + svg.namespaceURI + ',' + svg.prefix + ',' + svg.tagName);\
         console.log(document.title);\
         console.log(typeof NodeFilter + ',' + NodeFilter.SHOW_ELEMENT);\
         var tw = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT);\
         var seen = []; var n; while ((n = tw.nextNode())) { seen.push(n.localName); }\
         console.log(seen.join(','));",
    )
    .expect("reflection/ns script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "string,boolean,number",                        // typeof reflected attrs
            "T,T",                                          // title set reflects to attribute
            "true,true",                                    // hidden boolean reflects
            "false",                                        // hidden cleared
            "3",                                            // tabIndex long roundtrip
            "a,http://www.w3.org/1999/xhtml,A", // localName/namespaceURI/tagName (HTML upper)
            "rect,http://www.w3.org/2000/svg,svg,svg:rect", // createElementNS: localName=rect, tagName=qualified (prefix kept, not upper-cased)
            "Hi there",                                     // document.title whitespace-collapsed
            "object,1",                                     // NodeFilter present
            "a",                                            // tree walker over body finds the <a>
        ],
    );
}

#[test]
fn dom_traversal_on_boa() {
    dom_traversal_works::<script_engine_boa::BoaEngine>();
}

/// `Node.moveBefore` (moveBefore plan S3), against any backend: cross-parent
/// move, same-parent reorder, in-place no-op, the pre-move validity throws
/// (bad reference → NotFoundError; disconnected node and would-be cycle →
/// HierarchyRequestError), the node return value, and a move inside a detached
/// tree (same root, so allowed — moveBefore never adopts, it never crosses).
fn dom_move_before_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='a'><p id='p'></p></div>\
         <div id='b'><span id='bk'></span></div></body></html>",
    ));

    rt.eval(
        "function ids(c){ var o=[]; for (var i=0;i<c.length;i++) o.push(c[i].id); return o.join(','); }\
         var a = document.getElementById('a');\
         var b = document.getElementById('b');\
         var p = document.getElementById('p');\
         var bk = document.getElementById('bk');\
         b.moveBefore(p, null);\
         console.log(p.parentNode.id + ':' + ids(b.children) + ':' + ids(a.children));\
         b.moveBefore(p, bk);\
         console.log(ids(b.children));\
         b.moveBefore(p, bk);\
         console.log(ids(b.children));\
         try { b.moveBefore(p, a); } catch (e) { console.log(e.name); }\
         var d = document.createElement('div');\
         try { b.moveBefore(d, null); } catch (e) { console.log(e.name); }\
         try { p.moveBefore(b, null); } catch (e) { console.log(e.name); }\
         console.log(String(b.moveBefore(p, null) === p) + ':' + ids(b.children));\
         var host = document.createElement('div');\
         var x = document.createElement('span'); x.id = 'x';\
         var y = document.createElement('span'); y.id = 'y';\
         host.appendChild(x); host.appendChild(y);\
         host.moveBefore(y, x);\
         console.log(ids(host.children));",
    )
    .expect("moveBefore script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "b:bk,p:",               // cross-parent append: p under b, a emptied
            "p,bk",                  // reorder before bk
            "p,bk",                  // in-place move is a no-op
            "NotFoundError",         // reference not a child of the target
            "HierarchyRequestError", // a disconnected node cannot move in
            "HierarchyRequestError", // moving an ancestor under its descendant
            "true:bk,p",             // returns the node; p moved to the end
            "y,x",                   // a move inside one detached tree is legal
        ],
    );
}

#[test]
fn dom_move_before_on_boa() {
    dom_move_before_works::<script_engine_boa::BoaEngine>();
}

#[test]
fn dom_reflection_ns_on_boa() {
    dom_reflection_ns_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_reflection_ns_on_nova() {
    dom_reflection_ns_works::<script_engine_nova::NovaEngine>();
}

/// HTML interface table: per-tag constructors/prototypes and reflected IDL attrs
/// come from the declarative table, not hand-written element cases.
fn html_interface_table_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("http://example.test/base/index.html")
        .expect("base url");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><a id='a' href='p'></a><button id='b'></button><canvas id='c'></canvas><video id='v'></video><audio id='au'></audio></body></html>",
    ));

    rt.eval(
        "var a = document.getElementById('a');\
         var b = document.getElementById('b');\
         var c = document.getElementById('c');\
         var v = document.getElementById('v');\
         var au = document.getElementById('au');\
         var div = document.createElement('div');\
         console.log(typeof HTMLAnchorElement + ',' + typeof HTMLButtonElement + ',' + typeof HTMLCanvasElement + ',' + typeof HTMLMediaElement);\
         console.log(HTMLCanvasElement.name + ',' + HTMLButtonElement.name + ',' + HTMLMediaElement.name);\
         console.log(String(a instanceof HTMLAnchorElement) + ',' + String(b instanceof HTMLButtonElement) + ',' + String(c instanceof HTMLCanvasElement) + ',' + String(c instanceof HTMLElement));\
         console.log(String(a instanceof HTMLButtonElement) + ',' + String(b instanceof HTMLAnchorElement));\
         console.log(a.href + ',' + String('href' in div));\
         a.text = 'go'; console.log(a.text + ',' + a.textContent + ',' + String(a.getAttribute('text')));\
         b.disabled = true; console.log(String(b.disabled) + ',' + String(b.hasAttribute('disabled')) + ',' + String('disabled' in div));\
         console.log(String(v instanceof HTMLVideoElement) + ',' + String(v instanceof HTMLMediaElement) + ',' + String(au instanceof HTMLAudioElement) + ',' + String(au instanceof HTMLMediaElement));\
         v.src = 'clip.mp4'; au.controls = true; console.log(v.getAttribute('src') + ',' + String(au.hasAttribute('controls')));\
         console.log(String(c.width) + ',' + String(c.height));\
         c.width = 640; console.log(c.getAttribute('width') + ',' + String(c.width));\
         console.log(String(c.getContext === HTMLCanvasElement.prototype.getContext));\
         console.log(String(document.createElement('BUTTON') instanceof HTMLButtonElement));\
         var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg:rect');\
         console.log(String(svg instanceof Element) + ',' + String(svg instanceof HTMLElement));",
    )
    .expect("html interface table script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "function,function,function,function",
            "HTMLCanvasElement,HTMLButtonElement,HTMLMediaElement",
            "true,true,true,true",
            "false,false",
            "http://example.test/base/p,false",
            "go,go,null",
            "true,true,false",
            "true,true,true,true",
            "clip.mp4,true",
            "300,150",
            "640,640",
            "true",
            "true",
            "true,false",
        ],
    );
}

#[test]
fn html_interface_table_on_boa() {
    html_interface_table_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn html_interface_table_on_nova() {
    html_interface_table_works::<script_engine_nova::NovaEngine>();
}

/// Focused CustomElementRegistry follow-on slice: tighten custom-element name
/// validation, keep pending whenDefined promises stable, type-check getName,
/// and match the constructor/prototype property access order expected by the
/// WPT registry surface.
fn custom_elements_registry_contract_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));

    rt.eval(
        "globalThis.registryLog = [];\
         function thrown(fn){ try { fn(); return 'no-throw'; } catch(e){ return e.name; } }\
         console.log(thrown(function(){ customElements.getName(undefined); }));\
         console.log(thrown(function(){ customElements.define('a-Bc', function BadUpper(){}); }));\
         console.log(thrown(function(){ customElements.define('annotation-xml', function Reserved(){}); }));\
         console.log(String(customElements.whenDefined('pending-el') === customElements.whenDefined('pending-el')));\
         customElements.whenDefined('badname').then(function(){ registryLog.push('invalid:resolved'); }, function(e){ registryLog.push('invalid:' + e.name); });\
         var ctorCalls = [];\
         function Ordered(){}\
         Ordered.prototype.attributeChangedCallback = function(){};\
         Ordered.prototype = new Proxy(Ordered.prototype, { get: function(target, name){ registryLog.push('proto:' + String(name)); return target[name]; } });\
         var OrderedProxy = new Proxy(Ordered, { get: function(target, name){ ctorCalls.push(String(name)); return target[name]; } });\
         customElements.define('ordered-element', OrderedProxy);\
         console.log('ctor:' + ctorCalls.join('|'));\
         var noObservedCalls = [];\
         function NoObserved(){}\
         var NoObservedProxy = new Proxy(NoObserved, { get: function(target, name){ noObservedCalls.push(String(name)); if (name === 'observedAttributes') return 1; return target[name]; } });\
         customElements.define('no-observed-element', NoObservedProxy);\
         console.log('no-observed:' + noObservedCalls.join('|'));\
         customElements.define('dupe-element', function FirstDupe(){});\
         var dupeCalls = [];\
         var DupeProxy = new Proxy(function DupeProxy(){}, { get: function(target, name){ dupeCalls.push(String(name)); return target[name]; } });\
         console.log(thrown(function(){ customElements.define('dupe-element', DupeProxy); }) + ',' + String(dupeCalls.length));\
         var outerCalls = [];\
         var Outer = new Proxy(function Outer(){}, { get: function(target, name){ outerCalls.push(String(name)); customElements.define('inner-running-element', function Inner(){}); return target[name]; } });\
         console.log(thrown(function(){ customElements.define('outer-running-element', Outer); }));\
         console.log('outer:' + outerCalls.join('|'));\
         class BuiltIn extends HTMLButtonElement {}\
         customElements.define('named-builtin', BuiltIn, { extends: 'button' });\
         console.log(customElements.getName(BuiltIn));\
         class ResolvedEl extends HTMLElement {}\
         customElements.define('resolved-el', ResolvedEl);\
         customElements.whenDefined('resolved-el').then(function(value){ registryLog.push('resolved:' + String(value === ResolvedEl)); });\
         class LaterEl extends HTMLElement {}\
         customElements.whenDefined('later-el').then(function(value){ registryLog.push('later:' + String(value === LaterEl)); });\
         customElements.define('later-el', LaterEl);",
    )
    .expect("custom elements registry setup script");

    rt.run_microtasks();
    rt.eval("console.log('async:' + registryLog.join('|'));")
        .expect("custom elements registry async script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "TypeError",
            "SyntaxError",
            "SyntaxError",
            "true",
            "ctor:prototype|observedAttributes|disabledFeatures|formAssociated",
            "no-observed:prototype|disabledFeatures|formAssociated",
            "NotSupportedError,0",
            "NotSupportedError",
            "outer:prototype",
            "named-builtin",
            "async:proto:connectedCallback|proto:disconnectedCallback|proto:connectedMoveCallback|proto:adoptedCallback|proto:attributeChangedCallback|invalid:SyntaxError|resolved:true|later:true",
        ],
    );
}

#[test]
fn custom_elements_registry_contract_on_boa() {
    custom_elements_registry_contract_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn custom_elements_registry_contract_on_nova() {
    custom_elements_registry_contract_works::<script_engine_nova::NovaEngine>();
}

/// HTML constructor follow-on slice: direct `new` / `Reflect.construct`
/// construction now consults the custom-element definition table instead of
/// only the upgrade-time construction stack, while still preserving the WPT
/// sanity-check ordering around `NewTarget.prototype`.
fn custom_elements_html_constructor_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));

    rt.eval(
        "function thrown(fn){ try { fn(); return 'no-throw'; } catch(e){ return e.name; } }\
         console.log(thrown(function(){ new HTMLElement(); }));\
         class NotDefined extends HTMLElement {}\
         console.log(thrown(function(){ new NotDefined(); }));\
         class WrongAutonomous extends HTMLParagraphElement {}\
         customElements.define('wrong-autonomous', WrongAutonomous);\
         console.log(thrown(function(){ new WrongAutonomous(); }));\
         class WrongBuiltIn extends HTMLButtonElement {}\
         customElements.define('wrong-built-in', WrongBuiltIn, { extends: 'p' });\
         console.log(thrown(function(){ new WrongBuiltIn(); }));\
         class FancyEl extends HTMLElement {}\
         customElements.define('fancy-el', FancyEl);\
         var fancy = new FancyEl();\
         console.log(String(fancy instanceof FancyEl) + ',' + String(fancy instanceof Element) + ',' + fancy.localName + ',' + fancy.nodeName);\
         class SubFancy extends FancyEl {}\
         customElements.define('sub-fancy', SubFancy);\
         var sub = new SubFancy();\
         console.log(String(sub instanceof FancyEl) + ',' + String(sub instanceof SubFancy) + ',' + sub.localName);\
         class FancyButton extends HTMLButtonElement { constructor(){ super(); this.ready = 'yes'; } }\
         customElements.define('fancy-button', FancyButton, { extends: 'button' });\
         var button = new FancyButton();\
         console.log(String(button instanceof FancyButton) + ',' + String(button instanceof HTMLButtonElement) + ',' + button.localName + ',' + button.getAttribute('is') + ',' + button.ready);\
         class PlainCtor {}\
         customElements.define('plain-ctor-el', PlainCtor);\
         var plain = Reflect.construct(HTMLElement, [], PlainCtor);\
         console.log(String(plain instanceof PlainCtor) + ',' + String(plain.localName) + ',' + String(plain.nodeName));\
         class FailureCtor extends HTMLElement {}\
         customElements.define('failure-counting-element', FailureCtor, { extends: 'button' });\
         console.log(thrown(function(){ Reflect.construct(HTMLElement, [], FailureCtor); }));\
         class FailureParagraph extends HTMLParagraphElement {}\
         customElements.define('failure-counting-paragraph', FailureParagraph);\
         console.log(thrown(function(){ Reflect.construct(HTMLParagraphElement, [], FailureParagraph); }));",
    )
    .expect("custom elements html constructor script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "TypeError",
            "TypeError",
            "TypeError",
            "TypeError",
            "true,true,fancy-el,FANCY-EL",
            "true,true,sub-fancy",
            "true,true,button,fancy-button,yes",
            "true,undefined,undefined",
            "TypeError",
            "TypeError",
        ],
    );
}

#[test]
fn custom_elements_html_constructor_on_boa() {
    custom_elements_html_constructor_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn custom_elements_html_constructor_on_nova() {
    custom_elements_html_constructor_works::<script_engine_nova::NovaEngine>();
}

/// First custom-elements I3 slice: use the HTML interface table for customized
/// built-ins, upgrade existing matching nodes on define, support `{ is }`
/// creation, explicit upgrade of detached subtrees, and connected /
/// disconnected / attribute reactions invoked before the [CEReactions] member
/// that caused them returns.
fn custom_elements_customized_builtins_work<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><button id='old' is='x-fancy' data-state='seed'></button><button id='plain'></button><x-card id='card'></x-card></body></html>",
    ));

    rt.eval(
        "globalThis.ceLog = [];\
         function logReaction(s){ ceLog.push(s); }\
         function FancyButton(){ this.setAttribute('upgraded', 'yes'); }\
         FancyButton.observedAttributes = ['data-state', 'disabled'];\
         FancyButton.prototype = Object.create(HTMLButtonElement.prototype);\
         FancyButton.prototype.constructor = FancyButton;\
         FancyButton.prototype.connectedCallback = function(){ logReaction('connected:' + this.id); this.setAttribute('connected', 'yes'); };\
         FancyButton.prototype.disconnectedCallback = function(){ logReaction('disconnected:' + this.id); };\
         FancyButton.prototype.attributeChangedCallback = function(name, oldValue, newValue){ logReaction('attr:' + this.id + ':' + name + ':' + String(oldValue) + '>' + String(newValue)); };\
         customElements.define('x-fancy', FancyButton, { extends: 'button' });\
         var old = document.getElementById('old');\
         console.log(String(old instanceof FancyButton) + ',' + String(old instanceof HTMLButtonElement) + ',' + old.getAttribute('upgraded') + ',' + old.getAttribute('connected'));\
         old.setAttribute('data-state', 'hot');\
         old.disabled = true;\
         var made = document.createElement('button', { is: 'x-fancy' });\
         console.log(made.getAttribute('is') + ',' + String(made instanceof FancyButton) + ',' + made.getAttribute('upgraded') + ',' + String(made.isConnected));\
         document.body.appendChild(made);\
         document.body.removeChild(made);\
         console.log(String(made.isConnected) + ',' + String(made.getAttribute('connected')));\
         console.log(String(document.getElementById('plain') instanceof FancyButton));\
         function XCard(){ this.flag = 'card'; }\
         XCard.prototype = Object.create(HTMLElement.prototype);\
         XCard.prototype.constructor = XCard;\
         XCard.prototype.connectedCallback = function(){ logReaction('connected-card:' + this.id); };\
         customElements.define('x-card', XCard);\
         var card = document.getElementById('card');\
         console.log(String(card instanceof XCard) + ',' + String(card instanceof HTMLElement) + ',' + card.flag);\
         var detached = document.createElement('button', { is: 'x-late' });\
         function LateButton(){ this.setAttribute('late', 'yes'); }\
         LateButton.prototype = Object.create(HTMLButtonElement.prototype);\
         LateButton.prototype.constructor = LateButton;\
         customElements.define('x-late', LateButton, { extends: 'button' });\
         console.log(String(detached instanceof LateButton));\
         customElements.upgrade(detached);\
         console.log(String(detached instanceof LateButton) + ',' + detached.getAttribute('late'));\
         class ClassButton extends HTMLButtonElement { constructor(){ super(); this.classReady = 'ok'; } }\
         customElements.define('x-classy', ClassButton, { extends: 'button' });\
         var classy = document.createElement('button', { is: 'x-classy' });\
         console.log(String(classy instanceof ClassButton) + ',' + String(classy instanceof HTMLButtonElement) + ',' + classy.classReady);\
         console.log(String(customElements.get('x-fancy') === FancyButton) + ',' + customElements.getName(FancyButton));\
         console.log('events-sync:' + ceLog.length);",
    )
    .expect("custom elements customized built-ins script");

    rt.run_microtasks();
    rt.eval(
        "console.log('events:' + ceLog.join('|'));\
         console.log('post:' + document.getElementById('old').getAttribute('connected') + ',' + String(ceLog.length));",
    )
    .expect("custom elements reaction log script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true,true,yes,yes",
            "x-fancy,true,yes,false",
            "false,yes",
            "false",
            "true,true,card",
            "false",
            "true,yes",
            "true,true,ok",
            "true,x-fancy",
            "events-sync:7",
            "events:attr:old:data-state:null>seed|connected:old|attr:old:data-state:seed>hot|attr:old:disabled:null>|connected:|disconnected:|connected-card:card",
            "post:yes,7",
        ],
    );
}

#[test]
fn custom_elements_customized_builtins_on_boa() {
    custom_elements_customized_builtins_work::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn custom_elements_customized_builtins_on_nova() {
    custom_elements_customized_builtins_work::<script_engine_nova::NovaEngine>();
}

/// Minimal adoption slice over the HTML interface table bootstrap: track
/// ownerDocument across detached documents, enqueue adoptedCallback on
/// cross-document moves/adoptNode, and keep the callback ordering aligned with
/// the existing connected/disconnected microtask queue.
fn custom_elements_adoption_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));

    rt.eval(
        "document.title = 'main';\
         globalThis.adoptLog = [];\
         function logAdopt(s){ adoptLog.push(s); }\
         function XAdopt(){}\
         XAdopt.prototype = Object.create(HTMLElement.prototype);\
         XAdopt.prototype.constructor = XAdopt;\
         XAdopt.prototype.connectedCallback = function(){ logAdopt('connected:' + this.ownerDocument.title); };\
         XAdopt.prototype.disconnectedCallback = function(){ logAdopt('disconnected'); };\
         XAdopt.prototype.adoptedCallback = function(oldDocument, newDocument){ logAdopt('adopted:' + oldDocument.title + '>' + newDocument.title); };\
         customElements.define('x-adopt', XAdopt);\
         globalThis.otherDoc = document.implementation.createHTMLDocument('other');\
         globalThis.node = document.createElement('x-adopt');\
         console.log(String(node.ownerDocument === document));\
         document.body.appendChild(node);",
    )
    .expect("custom elements adoption setup script");

    rt.run_microtasks();
    rt.eval(
        "console.log('step1:' + adoptLog.join('|'));\
         adoptLog = [];\
         otherDoc.body.appendChild(node);",
    )
    .expect("custom elements adoption move script");

    rt.run_microtasks();
    rt.eval(
        "console.log(String(node.ownerDocument === otherDoc));\
         console.log('step2:' + adoptLog.join('|'));\
         adoptLog = [];\
         globalThis.detached = otherDoc.createElement('x-adopt');\
         console.log(String(detached.ownerDocument === otherDoc));\
         document.adoptNode(detached);",
    )
    .expect("custom elements detached adoptNode script");

    rt.run_microtasks();
    rt.eval(
        "console.log(String(detached.ownerDocument === document));\
         console.log('step3:' + adoptLog.join('|'));\
         adoptLog = [];\
         globalThis.connected = otherDoc.createElement('x-adopt');\
         otherDoc.body.appendChild(connected);",
    )
    .expect("custom elements connected setup script");

    rt.run_microtasks();
    rt.eval(
        "adoptLog = [];\
         document.adoptNode(connected);",
    )
    .expect("custom elements connected adoptNode script");

    rt.run_microtasks();
    rt.eval(
        "console.log(String(connected.ownerDocument === document) + ',' + String(connected.isConnected));\
         console.log('step4:' + adoptLog.join('|'));\
         adoptLog = [];\
         globalThis.parent = document.createElement('div');\
         globalThis.descendant = document.createElement('x-adopt');\
         parent.appendChild(descendant);\
         otherDoc.body.appendChild(parent);",
    )
    .expect("custom elements ancestor move setup script");

    rt.run_microtasks();
    rt.eval(
        "console.log(String(descendant.ownerDocument === otherDoc));\
         console.log('step5:' + adoptLog.join('|'));",
    )
    .expect("custom elements ancestor move script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true",
            "step1:connected:main",
            "true",
            "step2:disconnected|adopted:main>other|connected:other",
            "true",
            "true",
            "step3:adopted:other>main",
            "true,false",
            "step4:disconnected|adopted:other>main",
            "true",
            "step5:adopted:main>other|connected:other",
        ],
    );
}

#[test]
fn custom_elements_adoption_on_boa() {
    custom_elements_adoption_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn custom_elements_adoption_on_nova() {
    custom_elements_adoption_works::<script_engine_nova::NovaEngine>();
}

/// Probe: does the backend's `Proxy` support the traps a live HTMLCollection
/// needs (get for integer index, has, ownKeys)? Determines whether the exotic
/// collection can be a JS Proxy in the bootstrap vs needing an engine primitive.
fn proxy_capability<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "var p = new Proxy({}, {\
           get: function(t, k) { if (k === '0') return 'zero'; if (k === 'length') return 1; return undefined; },\
           has: function(t, k) { return k === '0'; },\
           ownKeys: function(t) { return ['0', 'length']; },\
           getOwnPropertyDescriptor: function(t, k) { return { value: (k==='0'?'zero':1), enumerable: true, configurable: true }; }\
         });\
         console.log(String(p[0]));\
         console.log(String(p.length));\
         console.log(String('0' in p));\
         console.log(Object.keys(p).join(','));",
    )
    .expect("proxy eval");
    assert_eq!(
        rt.host().borrow().console,
        vec!["zero", "1", "true", "0,length"]
    );
}

/// Live HTMLCollection / NodeList exotic semantics, against any backend:
/// liveness, item/namedItem, indexed + named access, Symbol.iterator, the
/// HTMLCollection-lacks-forEach / NodeList-has-forEach distinction, and
/// getOwnPropertyNames order (indices then deduped non-empty id/name).
fn dom_collections_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><span id='x'></span><span name='y'></span></body></html>",
    ));

    rt.eval(
        "var c = document.getElementsByTagName('span');\
         console.log(String(c.length) + ',' + c[0].id + ',' + c.item(1).getAttribute('name'));\
         console.log(c.namedItem('x').id + ',' + String(c.namedItem('nope')));\
         console.log(c['y'].getAttribute('name'));\
         console.log(String(Symbol.iterator in c) + ',' + String('forEach' in c) + ',' + String('values' in c));\
         console.log(Object.getOwnPropertyNames(c).join(','));\
         var seen = []; for (var i = 0; i < c.length; i++) seen.push(c[i].nodeName); \
         var it = ''; var a = c; for (var k = 0; k < a.length; k++) {} \
         document.body.appendChild(document.createElement('span'));\
         console.log(String(c.length));\
         var nl = document.body.childNodes;\
         console.log(String(nl.length) + ',' + String(typeof nl.forEach) + ',' + String('namedItem' in nl));\
         var acc = []; nl.forEach(function(n){ acc.push(n.nodeName); });\
         console.log(acc.join(','));",
    )
    .expect("collections script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "2,x,y",            // length, [0].id, item(1) name
            "x,null",           // namedItem hit / miss
            "y",                // named access c['y']
            "true,false,false", // Symbol.iterator yes; forEach/values no (HTMLCollection)
            "0,1,x,y",          // getOwnPropertyNames: indices 0,1 then names x,y
            "3",                // live: after appending a third span
            "3,function,false", // childNodes NodeList: 3 kids, has forEach, no namedItem
            "SPAN,SPAN,SPAN",   // forEach over the NodeList
        ],
    );
}

fn html_all_collection_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html id='root'><body><a id='first' name='same'></a>\
         <span id='same'></span><div name='ignored' id='42'></div>\
         <svg name='ignored'><g id='svg-id'></g></svg><input id='undefined'></body></html>",
    ));
    rt.eval(
        r#"
        function check(condition, message) { if (!condition) throw new Error(message); }
        function typeError(action) {
            try { action(); } catch (error) { return error instanceof TypeError; }
            return false;
        }
        const all = document.all;
        const root = document.documentElement;
        const anchor = document.getElementById('first');
        const span = document.getElementById('same');
        const duplicates = all.same;
        check(all === document.all, 'SameObject');
        check(!all && !Boolean(all) && (all || true) === true, 'legacy falsiness');
        check(typeof all === 'undefined', 'legacy typeof');
        check(null == all && all == null && undefined == all && all == undefined, 'legacy loose equality');
        check(all !== null && all !== undefined && (all ?? null) === all, 'retains object identity');
        check(all?.item(0) === root, 'optional property access');
        const wrapped = new Proxy(all, {});
        check(Boolean(wrapped) && typeof wrapped === 'function' && wrapped != null, 'proxy does not inherit the slot');
        const inherited = Object.create(all);
        check(Boolean(inherited) && typeof inherited === 'object' && inherited != null, 'prototype does not confer the slot');
        check(all instanceof HTMLAllCollection && !(all instanceof HTMLCollection), 'interface');
        check(Object.prototype.toString.call(all) === '[object HTMLAllCollection]', 'class string');
        check(all[0] === root && all[-0] === root && all.root === root, 'properties');
        check(all.item('0') === root && all.item('root') === root, 'item');
        check(all.item.length === 0 && all.namedItem.length === 1, 'method arities');
        check(all[42] === undefined && all.item(42) === null && all.namedItem(42).id === '42', 'index precedence');
        check(all.namedItem('ignored') === null && all['svg-id'].localName === 'g', 'eligible names');
        check(all.item(undefined) === null, 'optional argument');
        check(all.namedItem(undefined).id === 'undefined', 'required argument coercion');
        check(!('call' in all) && !(Symbol.iterator in all), 'prototype surface');
        check(typeError(() => new HTMLAllCollection()) && typeError(() => new all()), 'construction');
        check(typeError(() => all.namedItem()) && typeError(() => all.item(Symbol())), 'argument errors');
        check(typeError(() => all.item.call({})), 'method brand');
        check(typeError(() => Object.getOwnPropertyDescriptor(Document.prototype, 'all').get.call({})), 'getter brand');
        check(duplicates instanceof HTMLCollection && duplicates.length === 2, 'named subcollection');
        check(duplicates[0] === anchor && duplicates[1] === span, 'tree order');
        check(all.namedItem('same') !== duplicates && all.item('same') !== duplicates, 'fresh subcollections');
        check(!Object.keys(all).includes('same') && Object.keys(all).includes('0'), 'enumerability');
        const count = all.length;
        anchor.name = 'changed';
        check(duplicates.length === 1 && duplicates[0] === span && all.same === span, 'live name update');
        const added = document.createElement('input');
        added.name = 'same';
        document.body.appendChild(added);
        check(all.length === count + 1 && all[count] === added && duplicates[1] === added, 'live insertion');
        added.remove();
        check(all.length === count && duplicates.length === 1, 'live removal');
        const xmlDocument = new Document();
        const xmlRoot = xmlDocument.createElementNS('urn:test', 'root');
        xmlDocument.appendChild(xmlRoot);
        check(!Object.hasOwn(globalThis, '__domMakeHtmlDdaProxy'), 'native factory is private');
        globalThis.__domMakeHtmlDdaProxy = () => { throw new Error('spoofed factory'); };
        check(xmlDocument.all !== all && xmlDocument.all[0] === xmlRoot, 'independent document');
        check(!xmlDocument.all && typeof xmlDocument.all === 'undefined' && xmlDocument.all == null, 'independent HTMLDDA');
        delete globalThis.__domMakeHtmlDdaProxy;
        check(all(0) === root && all('root') === root, 'indexed and named call');
        check(all(undefined) === null && all() === null, 'optional call argument');
        check(all(42) === null, 'out-of-range index');
        check(all('same') === span, 'live named call');
        check(Function.prototype.call.call(all, {}, 'same') === span, 'receiver ignored by call');
        "#,
    )
    .expect("HTMLAllCollection script");
}

#[test]
fn html_all_collection_on_boa() {
    html_all_collection_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn html_all_collection_on_nova() {
    html_all_collection_works::<script_engine_nova::NovaEngine>();
}

#[test]
fn proxy_capability_on_boa() {
    proxy_capability::<script_engine_boa::BoaEngine>();
}

/// DOMTokenList (classList/relList) + dataset exotics, against any backend:
/// the iterable surface + brand + value + indexed access + replace, and
/// dataset camelCase<->kebab get/set/has/keys.
fn dom_tokenlist_dataset_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><a id='a' class='x y'></a></body></html>",
    ));

    rt.eval(
        "var a = document.getElementById('a');\
         var cl = a.classList;\
         console.log(Object.prototype.toString.call(cl));\
         console.log(String(typeof cl.values) + ',' + String(typeof cl.forEach) + ',' + String(Symbol.iterator in cl));\
         console.log(cl.value + ',' + String(cl.length) + ',' + cl[0] + ',' + cl[1]);\
         console.log(String(cl.replace('x', 'z')) + ',' + cl.value);\
         var seen = []; cl.forEach(function(t){ seen.push(t); }); console.log(seen.join(','));\
         a.rel = 'next prev'; console.log(String(a.relList.length) + ',' + a.relList.contains('prev'));\
         a.dataset.fooBar = 'v'; console.log(a.getAttribute('data-foo-bar'));\
         a.setAttribute('data-baz', 'w'); console.log(a.dataset.baz);\
         console.log(String('fooBar' in a.dataset) + ',' + String('nope' in a.dataset));\
         console.log(Object.keys(a.dataset).sort().join(','));\
         delete a.dataset.baz; console.log(String(a.hasAttribute('data-baz')));",
    )
    .expect("tokenlist/dataset script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "[object DOMTokenList]",  // brand
            "function,function,true", // values, forEach, Symbol.iterator
            "x y,2,x,y",              // value, length, [0], [1]
            "true,z y",               // replace('x','z') -> 'z y'
            "z,y",                    // forEach over tokens
            "2,true",                 // relList from rel='next prev'
            "v",                      // dataset.fooBar -> data-foo-bar
            "w",                      // data-baz -> dataset.baz
            "true,false",             // 'fooBar' in dataset, 'nope' not
            "baz,fooBar",             // Object.keys(dataset) (sorted)
            "false",                  // delete dataset.baz removed the attr
        ],
    );
}

/// URL reflected IDL attributes (`href`, `src`, …): the getter resolves the
/// content attribute against the document base URL, the setter stores the raw
/// string, and an absent attribute reflects as the empty string.
fn dom_url_reflection_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("http://example.com/dir/page.html")
        .expect("base url");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><a id='a' href='sub/x.html'></a><img id='i'></body></html>",
    ));
    rt.eval(
        "var a = document.getElementById('a');\
         console.log(a.href);\
         a.href = 'other.html'; console.log(a.getAttribute('href'));\
         console.log(a.href);\
         console.log(document.getElementById('i').src);",
    )
    .expect("url-reflection script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "http://example.com/dir/sub/x.html", // relative href resolved on get
            "other.html",                        // setter stored the raw value
            "http://example.com/dir/other.html", // re-resolved after set
            "",                                  // absent src reflects as ""
        ],
    );
}

fn hyperlink_url_components_work<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://example.test/page").unwrap();
    rt.load_dom(&StaticDocument::parse(
        "<html><head><base href='https://example.test:8443/links/'></head><body></body></html>",
    ));
    rt.eval(
        r#"
        function check(ok, label) { if (!ok) throw new Error(label); }
        ['a', 'area'].forEach(function(tag) {
          var link = document.createElement(tag);
          check(link.href === '' && link.protocol === ':' && link.origin === '', 'missing ' + tag);
          link.setAttribute('href', '../index?#');
          check(link.href === 'https://example.test:8443/index?#' && link.search === '' && link.hash === '', 'empty components ' + tag);
          check(link.protocol === 'https:' && link.host === 'example.test:8443' && link.port === '8443', 'host and scheme ' + tag);
          link.hostname = '[::1]'; link.search = '??q'; link.hash = '##f';
          check(link.toString() === 'https://[::1]:8443/index??q##f' && link.getAttribute('href') === link.href, 'component writes ' + tag);
          link.href = 'http://[';
          link.pathname = '/NO';
          check(link.href === 'http://[' && link.protocol === ':' && link.host === '', 'invalid ' + tag);
          link.href = 'item';
          var doc = document.implementation.createHTMLDocument('new owner');
          var base = doc.createElement('base');
          base.setAttribute('href', 'https://other.test/new/');
          doc.head.appendChild(base); doc.adoptNode(link);
          check(link.pathname === '/new/item' && link.origin === 'https://other.test', 'adopted ' + tag);
        });
        "#,
    )
    .expect("hyperlink URL component reflection");
}

#[test]
fn hyperlink_url_components_on_boa() {
    hyperlink_url_components_work::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn hyperlink_url_components_on_nova() {
    hyperlink_url_components_work::<script_engine_nova::NovaEngine>();
}

/// Form action URL reflection uses the owner document URL for missing and empty
/// values, and the current document base for nonempty values.
fn form_action_url_reflection_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://example.test/dir/page?query#fragment").unwrap();
    rt.load_dom(&StaticDocument::parse("<html><head><base href='https://cdn.test/a/'></head><body><form id='f' action='submit'><input id='i'><button id='b'></button></form></body></html>"));
    rt.eval(r#"
      function check(x, label) { if (!x) throw new Error(label); }
      var f = document.getElementById('f'), i = document.getElementById('i'), b = document.getElementById('b');
      var doc = 'https://example.test/dir/page?query#fragment';
      check(i.formAction === doc && b.formAction === doc, 'missing submitter action');
      f.removeAttribute('action'); check(f.action === doc, 'missing form action');
      [ [f,'action','action'], [i,'formAction','formaction'], [b,'formAction','formaction'] ].forEach(function(c) {
        var e=c[0], p=c[1], a=c[2];
        e.setAttribute(a, ''); check(e[p] === doc, 'empty ' + p);
        e[p] = '../next?q#f'; check(e.getAttribute(a) === '../next?q#f', 'raw ' + p);
        check(e[p] === 'https://cdn.test/next?q#f', 'resolved ' + p);
        e.setAttribute(a, 'http://['); check(e[p] === 'http://[', 'invalid ' + p);
        e[p] = '\uD800'; check(e.getAttribute(a) === '\uFFFD', 'USVString ' + p);
        e[p] = 'path';
      });
      document.querySelector('base').href = 'https://other.test/new/';
      check(f.action === 'https://other.test/new/path' && i.formAction === f.action && b.formAction === f.action, 'live base');
      f.action = 'parent'; i.removeAttribute('formaction'); b.removeAttribute('formaction');
      check(i.formAction === doc && b.formAction === doc, 'no inheritance');
      var other = document.implementation.createHTMLDocument('other');
      other.adoptNode(i); check(i.formAction === 'about:blank', 'adopted missing');
      i.formAction = 'http://['; check(i.formAction === 'http://[', 'adopted invalid');
      var frame = document.createElement('iframe'); document.body.appendChild(frame);
      var child = frame.contentDocument; child.adoptNode(b);
      check(b.formAction === 'about:blank', 'frame document URL');
      b.formAction = 'inherited'; check(b.formAction === 'https://other.test/new/inherited', 'frame inherited base');
    "#).expect("form action URL reflection");
    rt.set_document_encoding(crate::DocumentEncoding {
        encoding: encoding_rs::WINDOWS_1252,
        confidence: crate::EncodingConfidence::Certain,
    });
    rt.eval(r#"f.action = '?q=é'; if (f.action !== 'https://other.test/new/?q=%E9') throw new Error('legacy query');"#)
        .expect("legacy-encoded form action");
    rt.eval(r#"f.action = '?q=☃'; if (f.action !== 'https://other.test/new/?q=%26%239731%3B') throw new Error('legacy unmappable query');"#)
        .expect("legacy unmappable form action");
    rt.eval("f.action = '?q=é';").unwrap();
    rt.set_document_encoding(crate::DocumentEncoding {
        encoding: encoding_rs::UTF_16LE,
        confidence: crate::EncodingConfidence::Certain,
    });
    rt.eval(r#"if (f.action !== 'https://other.test/new/?q=%C3%A9') throw new Error('UTF-16 output encoding');"#)
        .expect("UTF-16 form action");
}

#[test]
fn form_action_url_reflection_on_boa() {
    form_action_url_reflection_works::<script_engine_boa::BoaEngine>();
}

#[cfg(target_pointer_width = "64")]
#[test]
fn form_action_url_reflection_on_nova() {
    form_action_url_reflection_works::<script_engine_nova::NovaEngine>();
}

#[test]
fn dom_collections_on_boa() {
    dom_collections_works::<script_engine_boa::BoaEngine>();
}
#[test]
fn dom_url_reflection_on_boa() {
    dom_url_reflection_works::<script_engine_boa::BoaEngine>();
}

/// DOMImplementation + multi-document, against any backend: hasFeature,
/// createHTMLDocument (with title + body), createDocument with a root element,
/// and queries scoping to the created document, not the primary one.
fn dom_implementation_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><p id='main'></p></body></html>",
    ));

    rt.eval(
        "console.log(String(document.implementation.hasFeature('x', 'y')));\
         var d = document.implementation.createHTMLDocument('Hello');\
         console.log(d.title + ',' + d.documentElement.tagName + ',' + (d.body ? d.body.tagName : 'no-body'));\
         var p = d.createElement('p'); p.id = 'sub'; d.body.appendChild(p);\
         console.log(d.getElementById('sub') ? d.getElementById('sub').id : 'not-found');\
         console.log(String(document.getElementById('sub')));\
         console.log(String(document.getElementById('main') ? 'main-here' : 'no-main'));\
         var xml = document.implementation.createDocument('urn:ns', 'root', null);\
         console.log(xml.documentElement.tagName + ',' + xml.documentElement.namespaceURI);",
    )
    .expect("implementation script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true",            // hasFeature always true
            "Hello,HTML,BODY", // createHTMLDocument: title, <html>, <body>
            "sub",             // getElementById scoped to the created doc
            "null",            // primary document does NOT see the created doc's #sub
            "main-here",       // primary document still finds its own #main
            "root,urn:ns",     // createDocument: root element + namespace
        ],
    );
}

/// An iframe owns a stable initial child document/window pair. Fragment
/// replacement and queries stay scoped to that document, while hosts that do
/// not specialize nested style contexts inherit the ordinary computed-style
/// handler behavior.
fn iframe_initial_document_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;

    struct Stub;
    impl crate::ComputedStyleHandler for Stub {
        fn computed_value(&self, _node: u64, property: &str) -> Option<String> {
            (property == "color").then(|| "rgb(1, 2, 3)".to_string())
        }
    }

    let mut rt = Runtime::<E>::new().expect("runtime");
    // Each browsing context has its own document arena and host providers.
    rt.set_child_host_initializer(|_, host| {
        host.borrow_mut().computed_style = Some(std::rc::Rc::new(Stub));
    });
    rt.load_dom(&StaticDocument::parse(
        "<html><body><iframe id='frame'></iframe></body></html>",
    ));
    rt.set_computed_style_handler(Box::new(Stub));
    rt.eval(
        "var child = frame.contentDocument; var win = frame.contentWindow;\
         child.body.innerHTML = '<style>div { color: red; }</style><div id=\"inside\">ok</div>';\
         console.log(String(child === frame.contentDocument) + '|' +\
           String(win === frame.contentWindow) + '|' + String(win.document === child));\
         console.log(child.body.innerHTML);\
         console.log(child.querySelector('#inside').textContent + '|' +\
           String(document.querySelector('#inside')) + '|' +\
           win.getComputedStyle(child.querySelector('#inside')).color);",
    )
    .expect("iframe initial-document script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true|true|true",
            "<style>div { color: red; }</style><div id=\"inside\">ok</div>",
            "ok|null|rgb(1, 2, 3)",
        ],
    );
}

#[test]
fn iframe_initial_document_on_boa() {
    iframe_initial_document_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn iframe_initial_document_on_nova() {
    iframe_initial_document_works::<script_engine_nova::NovaEngine>();
}

/// `element.style` is a CSSStyleDeclaration over the inline `style` attribute:
/// getPropertyValue / camelCase get + set / setProperty / removeProperty /
/// length / item / cssText / `in`, all writing back to the attribute.
fn element_style_inline_cssom<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='d' style='color: red; font-size: 12px'></div></body></html>",
    ));
    rt.eval(
        "var s = document.getElementById('d').style;\
         console.log(s.color + ',' + s.fontSize + ',' + s.getPropertyValue('font-size'));\
         console.log(s.length + ',' + s.item(0) + ',' + s.item(1));\
         s.color = 'blue'; s.setProperty('margin-top', '4px'); s.fontWeight = 'bold';\
         console.log(document.getElementById('d').getAttribute('style'));\
         console.log(s.removeProperty('font-size') + ',' + ('color' in s) + ',' + ('display' in s));\
         s.cssText = 'padding: 1px; color: green';\
         console.log(s.cssText + ',' + s.color);\
         document.getElementById('d').style = 'width: 7px';\
         console.log(document.getElementById('d').style.cssText);",
    )
    .expect("style script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "red,12px,12px",     // .color, .fontSize (camelCase), getPropertyValue
            "2,color,font-size", // length, item(0), item(1)
            "color: blue; font-size: 12px; margin-top: 4px; font-weight: bold;",
            "12px,true,false", // removeProperty returns old; 'color' in / 'display' in
            "padding: 1px; color: green;,green", // cssText set + read; .color
            "width: 7px;",     // [PutForwards=cssText] assignment
        ],
    );
}

#[test]
fn element_style_inline_cssom_on_boa() {
    element_style_inline_cssom::<script_engine_boa::BoaEngine>();
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn element_style_inline_cssom_on_nova() {
    element_style_inline_cssom::<script_engine_nova::NovaEngine>();
}

/// A selected CSS engine can canonicalize supported inline values, reject
/// values it can prove invalid, and pass unfamiliar syntax through unchanged.
fn element_style_routes_through_inline_handler<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;

    struct Stub;
    impl crate::InlineStyleHandler for Stub {
        fn canonicalize(&self, property: &str, value: &str) -> crate::InlineStyleValueResult {
            if value == "invalid" {
                crate::InlineStyleValueResult::Invalid
            } else if property == "color" && value.eq_ignore_ascii_case("red") {
                crate::InlineStyleValueResult::Canonical("#ff0000".to_string())
            } else {
                crate::InlineStyleValueResult::PassThrough
            }
        }
    }

    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='d' style='color: red; width: Raw'></div></body></html>",
    ));
    rt.set_inline_style_handler(Box::new(Stub));
    rt.eval(
        "var s = document.getElementById('d').style;\
         console.log(s.color + '|' + s.width);\
         s.color = 'invalid'; s.marginTop = '4PX';\
         console.log(s.color + '|' + s.marginTop);\
         s.cssText = 'color: red; height: invalid; width: Raw';\
         console.log(s.cssText);\
         console.log(String(CSS.supports('color', 'red')) + '|' +\
           String(CSS.supports('color: invalid')) + '|' +\
           String(CSS.supports('width', 'Raw')) + '|' +\
           String(CSS.supports('--token', 'anything')));",
    )
    .expect("inline style handler script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "#ff0000|Raw",
            "#ff0000|4PX",
            "color: #ff0000; width: Raw;",
            "true|false|false|true",
        ]
    );
}

#[test]
fn element_style_routes_through_inline_handler_on_boa() {
    element_style_routes_through_inline_handler::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn element_style_routes_through_inline_handler_on_nova() {
    element_style_routes_through_inline_handler::<script_engine_nova::NovaEngine>();
}

/// Shorthand behavior stays generic in Script Runtime: the selected CSS engine
/// supplies ordered components, canonical expansion, and reconstruction.
fn element_style_reflects_inline_shorthands<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;

    struct Stub;
    impl crate::InlineStyleHandler for Stub {
        fn canonicalize(&self, property: &str, value: &str) -> crate::InlineStyleValueResult {
            match (property, value) {
                ("pair-second", "") => crate::InlineStyleValueResult::Invalid,
                ("pair", "left right") => crate::InlineStyleValueResult::Expanded(vec![
                    ("pair-first".to_string(), "left".to_string()),
                    ("pair-second".to_string(), "right".to_string()),
                ]),
                ("pair", "next final") => crate::InlineStyleValueResult::Expanded(vec![
                    ("pair-first".to_string(), "next".to_string()),
                    ("pair-second".to_string(), "final".to_string()),
                ]),
                // The runtime must reject a malformed native expansion before
                // it removes any existing components from the declaration map.
                ("pair", "malformed") => crate::InlineStyleValueResult::Expanded(vec![
                    ("pair-first".to_string(), "wrong".to_string()),
                    ("wrong-second".to_string(), "order".to_string()),
                ]),
                ("pair", "escaped") => crate::InlineStyleValueResult::Expanded(vec![
                    ("pair-first".to_string(), "left\\right".to_string()),
                    ("pair-second".to_string(), "next\tline\nend".to_string()),
                ]),
                ("pair", "var(--pair)") => crate::InlineStyleValueResult::SupportedDeferred,
                ("pair", _) => crate::InlineStyleValueResult::Invalid,
                _ => crate::InlineStyleValueResult::PassThrough,
            }
        }

        fn shorthand_components(&self, property: &str) -> Vec<String> {
            if property == "pair" {
                vec!["pair-first".to_string(), "pair-second".to_string()]
            } else {
                Vec::new()
            }
        }

        fn shorthands(&self) -> Vec<String> {
            vec!["pair".to_string()]
        }

        fn reconstruct_shorthand(
            &self,
            property: &str,
            components: &[(String, String)],
        ) -> Option<String> {
            if property != "pair"
                || components.len() != 2
                || components[0].0 != "pair-first"
                || components[1].0 != "pair-second"
            {
                return None;
            }
            Some(format!("{} {}", components[0].1, components[1].1))
        }
    }

    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='d' style='other: keep; pair: left right'></div></body></html>",
    ));
    rt.set_inline_style_handler(Box::new(Stub));
    rt.eval(
        "var s = document.getElementById('d').style;\
         console.log(s.getPropertyValue('pair') + '|' + s.getPropertyValue('pair-first') + '|' +\
           s.getPropertyValue('pair-second') + '|' + s.length + '|' + s.item(0) + '|' + s.item(1) + '|' + s.item(2));\
         console.log(s.cssText);\
         s.setProperty('pair', 'invalid'); console.log(s.getPropertyValue('pair') + '|' + s.cssText);\
         s.setProperty('pair-first', ''); console.log(s.getPropertyValue('pair') + '|' + s.cssText);\
         s.setProperty('pair', 'next final');\
         try { s.setProperty('pair', 'malformed'); } catch (e) { console.log(e.name); }\
         console.log(s.getPropertyValue('pair') + '|' + s.cssText);\
         console.log(s.removeProperty('pair') + '|' + s.cssText);\
         s.setProperty('pair', 'var(--pair)');\
         console.log(s.getPropertyValue('pair') + '|' + s.getPropertyValue('pair-first') + '|' +\
           s.getPropertyValue('pair-second') + '|' + s.length + '|' + s.item(0) + '|' +\
           s.item(1) + '|' + s.item(2) + '|' + s.cssText);\
         s.setProperty('pair-first', 'changed');\
         console.log(s.getPropertyValue('pair') + '|' + s.getPropertyValue('pair-first') + '|' +\
           s.getPropertyValue('pair-second') + '|' + s.cssText);\
         document.getElementById('d').setAttribute('style', document.getElementById('d').getAttribute('style'));\
         console.log(s.getPropertyValue('pair') + '|' + s.getPropertyValue('pair-second') + '|' +\
           s.length + '|' + s.cssText);\
         s.setProperty('pair', 'escaped');\
         console.log(s.getPropertyValue('pair-first') + '|' + s.getPropertyValue('pair-second'));\
         console.log(String(CSS.supports('pair', 'left right')) + '|' +\
           String(CSS.supports('pair', 'var(--pair)')) + '|' +\
           String(CSS.supports('pair', 'invalid')));\
         s.setProperty('pair', ''); console.log(s.cssText);",
    )
    .expect("inline shorthand reflection script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "left right|left|right|3|other|pair-first|pair-second",
            "other: keep; pair: left right;",
            "left right|other: keep; pair: left right;",
            "|other: keep; pair-second: right;",
            "TypeError",
            "next final|other: keep; pair: next final;",
            "next final|other: keep;",
            "var(--pair)|||3|other|pair-first|pair-second|other: keep; pair: var(--pair);",
            "|changed||other: keep; pair-first: changed; pair-second: ;",
            "||2|other: keep; pair-first: changed;",
            "left\\right|next\tline\nend",
            "true|true|false",
            "other: keep;",
        ]
    );
}

#[test]
fn element_style_reflects_inline_shorthands_on_boa() {
    element_style_reflects_inline_shorthands::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn element_style_reflects_inline_shorthands_on_nova() {
    element_style_reflects_inline_shorthands::<script_engine_nova::NovaEngine>();
}

/// `getComputedStyle(el)` reads through the host `ComputedStyleHandler` seam:
/// supported longhands resolve (camelCase + getPropertyValue), unsupported
/// ones yield "", and the declaration is read-only.
fn get_computed_style_reads_handler<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    struct Stub;
    impl crate::ComputedStyleHandler for Stub {
        fn computed_value(&self, _node: u64, property: &str) -> Option<String> {
            match property {
                "color" => Some("rgb(0, 0, 0)".to_string()),
                "display" => Some("block".to_string()),
                "font-size" => Some("16px".to_string()),
                _ => None,
            }
        }
    }
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='d'></div></body></html>",
    ));
    rt.set_computed_style_handler(Box::new(Stub));
    rt.eval(
        "var cs = getComputedStyle(document.getElementById('d'));\
         console.log(cs.color + ',' + cs.fontSize + ',' + cs.getPropertyValue('display'));\
         console.log(cs.getPropertyValue('margin-top') + '|' + cs.marginTop + '|' + cs.bogus);\
         console.log(String('color' in cs) + '|' + String('margin-top' in cs));\
         cs.color = 'red'; console.log(cs.color);",
    )
    .expect("computed-style script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "rgb(0, 0, 0),16px,block", // color, fontSize (camelCase), getPropertyValue
            "||",                      // unsupported longhands -> ""
            "true|false",              // membership follows supported values
            "rgb(0, 0, 0)",            // read-only: the set was ignored
        ],
    );
}

#[test]
fn get_computed_style_reads_handler_on_boa() {
    get_computed_style_reads_handler::<script_engine_boa::BoaEngine>();
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn get_computed_style_reads_handler_on_nova() {
    get_computed_style_reads_handler::<script_engine_nova::NovaEngine>();
}

/// `document.styleSheets` is a stable live list over the host's retained
/// author sheets, with CSSOM mutation errors surfaced as DOMExceptions.
fn stylesheet_cssom_routes_to_handler<E: ScriptEngine>() {
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone)]
    struct Stub {
        rules: Rc<RefCell<Vec<Vec<String>>>>,
    }
    impl crate::StyleSheetHandler for Stub {
        fn sheet_count(&self) -> usize {
            self.rules.borrow().len()
        }

        fn rule_count(&self, sheet: usize) -> Option<usize> {
            self.rules.borrow().get(sheet).map(Vec::len)
        }

        fn insert_rule(
            &self,
            sheet: usize,
            rule: &str,
            index: usize,
        ) -> Result<usize, crate::StyleSheetMutationError> {
            let mut sheets = self.rules.borrow_mut();
            let rules = sheets
                .get_mut(sheet)
                .ok_or(crate::StyleSheetMutationError::IndexSize)?;
            if index > rules.len() {
                return Err(crate::StyleSheetMutationError::IndexSize);
            }
            if !rule.trim_start().starts_with('.') {
                return Err(crate::StyleSheetMutationError::Syntax(
                    "expected a style rule".to_string(),
                ));
            }
            rules.insert(index, rule.to_string());
            Ok(index)
        }

        fn delete_rule(
            &self,
            sheet: usize,
            index: usize,
        ) -> Result<(), crate::StyleSheetMutationError> {
            let mut sheets = self.rules.borrow_mut();
            let rules = sheets
                .get_mut(sheet)
                .ok_or(crate::StyleSheetMutationError::IndexSize)?;
            if index >= rules.len() {
                return Err(crate::StyleSheetMutationError::IndexSize);
            }
            rules.remove(index);
            Ok(())
        }
    }

    let rules = Rc::new(RefCell::new(vec![vec![".a { color: red; }".into()]]));
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_stylesheet_handler(Box::new(Stub {
        rules: rules.clone(),
    }));
    rt.eval(
        "var list = document.styleSheets; var sheet = list[0];\
         var detached = new Document(); var empty = detached.styleSheets;\
         console.log([empty !== list, empty === detached.styleSheets, empty.length, empty.item(0)].join('|'));\
         console.log(String(list === document.styleSheets) + '|' +\
           String(list instanceof StyleSheetList) + '|' + String(sheet instanceof CSSStyleSheet));\
         console.log(list.length + '|' + sheet.cssRules.length + '|' +\
           String(sheet.cssRules instanceof CSSRuleList));\
         console.log(String(sheet.insertRule('.b { color: blue; }', 1)) + '|' +\
           sheet.cssRules.length + '|' + String(sheet === list.item(0)));\
         try { sheet.insertRule('.c {}', 9); } catch (e) { console.log(e.name); }\
         try { sheet.insertRule('not a rule', 2); } catch (e) { console.log(e.name); }\
         console.log(sheet.cssRules.length);\
         sheet.deleteRule(0); console.log(sheet.cssRules.length);",
    )
    .expect("stylesheet CSSOM script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true|true|0|",
            "true|true|true",
            "1|1|true",
            "1|2|true",
            "IndexSizeError",
            "SyntaxError",
            "2",
            "1",
        ],
    );
    assert_eq!(rules.borrow()[0], vec![".b { color: blue; }"]);
}

#[test]
fn stylesheet_cssom_routes_to_handler_on_boa() {
    stylesheet_cssom_routes_to_handler::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn stylesheet_cssom_routes_to_handler_on_nova() {
    stylesheet_cssom_routes_to_handler::<script_engine_nova::NovaEngine>();
}

/// Imported sheets stay out of `document.styleSheets`, but the parent rule and
/// child sheet retain their CSSOM ownership relationship.
fn imported_stylesheet_cssom_relationships<E: ScriptEngine>() {
    struct Stub;

    impl crate::StyleSheetHandler for Stub {
        fn sheet_count(&self) -> usize {
            1
        }

        fn rule_count(&self, sheet: usize) -> Option<usize> {
            (sheet == 0).then_some(2)
        }

        fn insert_rule(
            &self,
            _sheet: usize,
            _rule: &str,
            _index: usize,
        ) -> Result<usize, crate::StyleSheetMutationError> {
            Err(crate::StyleSheetMutationError::IndexSize)
        }

        fn delete_rule(
            &self,
            _sheet: usize,
            _index: usize,
        ) -> Result<(), crate::StyleSheetMutationError> {
            Err(crate::StyleSheetMutationError::IndexSize)
        }

        fn sheet_key(&self, sheet: usize) -> Option<String> {
            (sheet == 0).then(|| "parent".to_owned())
        }

        fn rule_count_by_key(&self, key: &str) -> Option<usize> {
            match key {
                "parent" => Some(2),
                "child" => Some(1),
                _ => None,
            }
        }

        fn import_rule_by_key(
            &self,
            key: &str,
            index: usize,
        ) -> Option<crate::StyleSheetImportRule> {
            (key == "parent" && index == 0).then(|| crate::StyleSheetImportRule {
                href: "child.css".to_owned(),
                media: Some("screen".to_owned()),
                child_sheet_key: Some("child".to_owned()),
            })
        }

        fn import_owner_by_key(&self, key: &str) -> Option<crate::StyleSheetImportOwner> {
            (key == "child").then(|| crate::StyleSheetImportOwner {
                parent_sheet_key: "parent".to_owned(),
                import_index: 0,
            })
        }
    }

    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_stylesheet_handler(Box::new(Stub));
    rt.eval(
        "var parent = document.styleSheets[0];\
         var rule = parent.cssRules.item(0);\
         var child = rule.styleSheet;\
         console.log(document.styleSheets.length + '|' + parent.cssRules.length + '|' +\
           String(rule instanceof CSSImportRule) + '|' + String(parent.cssRules.item(1) === null));\
         console.log(rule.href + '|' + rule.media.mediaText + '|' +\
           String(rule.parentStyleSheet === parent) + '|' +\
           String(child.ownerNode === null) + '|' +\
           String(child.ownerRule === rule) + '|' + child.cssRules.length);",
    )
    .expect("import CSSOM script");
    assert_eq!(
        rt.host().borrow().console,
        vec!["1|2|true|true", "child.css|screen|true|true|true|1"],
    );
}

#[test]
fn imported_stylesheet_cssom_relationships_on_boa() {
    imported_stylesheet_cssom_relationships::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn imported_stylesheet_cssom_relationships_on_nova() {
    imported_stylesheet_cssom_relationships::<script_engine_nova::NovaEngine>();
}

/// `document.cookie` reads the host `CookieProvider` (get) and forwards an
/// assignment (set), the cookie convergence seam (native session store).
fn document_cookie_reads_and_writes_provider<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Stub {
        written: Rc<RefCell<Vec<String>>>,
    }
    impl crate::CookieProvider for Stub {
        fn get_cookies(&self) -> String {
            "sid=abc; theme=dark".to_string()
        }
        fn set_cookie(&self, cookie: &str) {
            self.written.borrow_mut().push(cookie.to_string());
        }
    }

    let written = Rc::new(RefCell::new(Vec::new()));
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));
    rt.set_cookie_provider(Box::new(Stub {
        written: written.clone(),
    }));
    rt.eval(
        "console.log(document.cookie);\
         document.cookie = 'new=1; Path=/';\
         console.log(document.cookie);",
    )
    .expect("document.cookie script");

    // The stub's get is constant, so both reads match; the write was forwarded.
    assert_eq!(
        rt.host().borrow().console,
        vec!["sid=abc; theme=dark", "sid=abc; theme=dark"],
    );
    assert_eq!(*written.borrow(), vec!["new=1; Path=/".to_string()]);
}

#[test]
fn document_cookie_reads_and_writes_provider_on_boa() {
    document_cookie_reads_and_writes_provider::<script_engine_boa::BoaEngine>();
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn document_cookie_reads_and_writes_provider_on_nova() {
    document_cookie_reads_and_writes_provider::<script_engine_nova::NovaEngine>();
}

#[test]
fn dom_tokenlist_dataset_on_boa() {
    dom_tokenlist_dataset_works::<script_engine_boa::BoaEngine>();
}

/// Repro of the WPT reflection harness's setup (reflection.js getDocument):
/// `document.implementation.createHTMLDocument("")` then query the created doc.
/// This path regressed reflection-* files to ERROR; the assertion diff pinpoints
/// what is non-callable / wrong on the created document.
fn dom_created_doc_queryable<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));

    rt.eval(
        "var d = document.implementation.createHTMLDocument('');\
         console.log(typeof d.getElementsByTagName);\
         console.log(typeof d.createElement);\
         var bodies = d.getElementsByTagName('body');\
         console.log(typeof bodies + ',' + String(bodies.length));\
         var p = d.createElement('p'); d.body.appendChild(p);\
         console.log(String(d.getElementsByTagName('p').length));",
    )
    .expect("created-doc query script");

    assert_eq!(
        rt.host().borrow().console,
        vec!["function", "function", "object,1", "1"],
    );
}

/// CharacterData / Text / Comment interface + Node identity, against any
/// backend: the prototype chain + instanceof, data/length, the substring
/// mutators with IndexSizeError, constructors, splitText, isEqualNode,
/// compareDocumentPosition, isConnected, ownerDocument.
fn dom_characterdata_identity_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='p'></div></body></html>",
    ));

    rt.eval(
        "function thrown(fn){ try { fn(); return 'no-throw'; } catch(e){ return e.name; } }\
         var t = new Text('hello');\
         console.log(String(t instanceof Text) + ',' + String(t instanceof CharacterData) + ',' + String(t instanceof Node));\
         console.log(t.data + ',' + String(t.length) + ',' + t.nodeValue);\
         console.log(String(t.ownerDocument === document));\
         t.appendData(' world'); console.log(t.data);\
         t.insertData(5, ','); console.log(t.data);\
         t.deleteData(0, 6); console.log(t.data);\
         console.log(t.substringData(0, 5));\
         t.replaceData(0, 5, 'WORLD'); console.log(t.data);\
         console.log(thrown(function(){ t.substringData(999, 1); }));\
         var c = new Comment('cm'); console.log(String(c instanceof Comment) + ',' + String(c instanceof CharacterData) + ',' + c.data);\
         var a = document.createElement('div'); a.setAttribute('x','1'); a.textContent='hi';\
         var b = document.createElement('div'); b.setAttribute('x','1'); b.textContent='hi';\
         console.log(String(a.isEqualNode(b)));\
         b.setAttribute('x','2'); console.log(String(a.isEqualNode(b)));\
         var p = document.getElementById('p'); var s1=document.createElement('span'); var s2=document.createElement('span');\
         p.appendChild(s1); p.appendChild(s2);\
         var fol = s1.compareDocumentPosition(s2);\
         console.log(String(!!(fol & Node.DOCUMENT_POSITION_FOLLOWING)) + ',' + String(!!(s2.compareDocumentPosition(s1) & Node.DOCUMENT_POSITION_PRECEDING)));\
         console.log(String(s1.isConnected) + ',' + String(a.isConnected));",
    )
    .expect("characterdata/identity script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true,true,true", // Text instanceof chain
            "hello,5,hello",  // data, length, nodeValue
            "true",           // ownerDocument === document
            "hello world",    // appendData
            "hello, world",   // insertData at 5
            " world",         // deleteData first 6
            " worl",          // substringData(0,5) — read-only, data stays " world"
            "WORLDd",         // replaceData(0,5,'WORLD') over " world" keeps the 6th char
            "IndexSizeError", // substringData out of range
            "true,true,cm",   // Comment instanceof + data
            "true",           // isEqualNode: identical
            "false",          // isEqualNode: differing attr
            "true,true",      // compareDocumentPosition FOLLOWING / PRECEDING
            "true,false",     // isConnected: in-tree vs detached
        ],
    );
}

#[test]
fn dom_created_doc_queryable_on_boa() {
    dom_created_doc_queryable::<script_engine_boa::BoaEngine>();
}

#[test]
fn dom_characterdata_identity_on_boa() {
    dom_characterdata_identity_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_characterdata_identity_on_nova() {
    dom_characterdata_identity_works::<script_engine_nova::NovaEngine>();
}

/// DocumentFragment + cloneNode, against any backend: a fragment is nodeType 11
/// and an `instanceof DocumentFragment`; it holds children and is queryable;
/// shallow vs deep cloneNode copy element attributes and (deep) the subtree.
fn dom_fragment_clone_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));

    rt.eval(
        "var f = document.createDocumentFragment();\
         console.log(String(f.nodeType) + ',' + String(f instanceof DocumentFragment) + ',' + String(f instanceof Node));\
         var d = document.createElement('div'); d.id = 'x'; d.setAttribute('class','c'); f.appendChild(d);\
         d.appendChild(document.createElement('span'));\
         console.log(String(f.childNodes.length) + ',' + (f.getElementById ? (f.getElementById('x') ? 'found' : 'miss') : 'no-gebid'));\
         console.log(String(f.querySelector('span') !== null));\
         var shallow = d.cloneNode(false);\
         console.log(shallow.tagName + ',' + shallow.id + ',' + shallow.getAttribute('class') + ',' + String(shallow.childNodes.length));\
         var deep = d.cloneNode(true);\
         console.log(String(deep.childNodes.length) + ',' + deep.firstChild.tagName);\
         console.log(String(new DocumentFragment() instanceof DocumentFragment));",
    )
    .expect("fragment/clone script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "11,true,true", // fragment nodeType + instanceof chain
            "1,found",      // one child; getElementById scoped to the fragment
            "true",         // querySelector('span') finds the nested element
            "DIV,x,c,0",    // shallow clone: tag/id/class copied, no children
            "1,SPAN",       // deep clone: child subtree copied
            "true",         // new DocumentFragment()
        ],
    );
}

#[test]
fn dom_fragment_clone_on_boa() {
    dom_fragment_clone_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_fragment_clone_on_nova() {
    dom_fragment_clone_works::<script_engine_nova::NovaEngine>();
}

#[test]
fn dom_implementation_on_boa() {
    dom_implementation_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_implementation_on_nova() {
    dom_implementation_works::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_tokenlist_dataset_on_nova() {
    dom_tokenlist_dataset_works::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_collections_on_nova() {
    dom_collections_works::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_url_reflection_on_nova() {
    dom_url_reflection_works::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn proxy_capability_on_nova() {
    proxy_capability::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_traversal_on_nova() {
    dom_traversal_works::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_element_surface_on_nova() {
    dom_element_surface_works::<script_engine_nova::NovaEngine>();
}

#[test]
fn load_dom_on_boa() {
    load_dom_works::<script_engine_boa::BoaEngine>();
}

#[test]
fn load_dom_finds_self_closing_input_on_boa() {
    load_dom_finds_self_closing_input::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn load_dom_on_nova() {
    load_dom_works::<script_engine_nova::NovaEngine>();
}

/// Node-level EventTarget with tree propagation, against any backend: a
/// bubbling event fires on the target then ancestors (with `target` /
/// `currentTarget` set); a non-bubbling event does not reach ancestors;
/// `stopPropagation` halts the climb; `stopImmediatePropagation` halts the
/// current node's remaining listeners and later nodes.
///
/// This is the **JS column** of the event-dispatch conformance table shared
/// with the native dispatcher. Its twin — the same scenarios over
/// `GenetAppRunner::dispatch_click` — is `xilem-serval`'s
/// `stop_propagation_halts_the_bubble_walk` / `prevent_default_is_visible_to_the_caller`.
/// Both must satisfy one contract; see
/// `design_docs/archive_docs/2026-12-07/2026-06-01_event_model_convergence_plan.md`. Change one, mirror the other.
fn dom_node_events_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");

    rt.eval(
        "var parent = document.createElement('div');\
         var child = document.createElement('span');\
         parent.appendChild(child);\
         document.appendChild(parent);\
         child.addEventListener('ping', function(e){ console.log('child:' + e.target.tagName); });\
         parent.addEventListener('ping', function(e){ console.log('parent:' + e.currentTarget.tagName); });\
         child.dispatchEvent(new Event('ping', { bubbles: true }));\
         parent.addEventListener('solo', function(){ console.log('solo-bubbled-SHOULD-NOT'); });\
         child.dispatchEvent(new Event('solo'));\
         child.addEventListener('stop', function(e){ e.stopPropagation(); console.log('child-stop'); });\
         parent.addEventListener('stop', function(){ console.log('parent-stop-SHOULD-NOT'); });\
         child.dispatchEvent(new Event('stop', { bubbles: true }));\
         child.addEventListener('imm', function(e){ e.stopImmediatePropagation(); console.log('imm-1'); });\
         child.addEventListener('imm', function(){ console.log('imm-2-SHOULD-NOT'); });\
         parent.addEventListener('imm', function(){ console.log('imm-parent-SHOULD-NOT'); });\
         child.dispatchEvent(new Event('imm', { bubbles: true }));\
         child.addEventListener('once', function(){ console.log('once-fired'); }, { once: true });\
         child.dispatchEvent(new Event('once'));\
         child.dispatchEvent(new Event('once'));\
         var le = document.createEvent('Event');\
         child.addEventListener('legacy', function(e){ console.log('legacy:' + e.type + ':' + e.bubbles); });\
         le.initEvent('legacy', true, true);\
         child.dispatchEvent(le);\
         child.addEventListener('pasv', function(e){ e.preventDefault(); }, { passive: true });\
         var pe = new Event('pasv', { cancelable: true });\
         var notCanceled = child.dispatchEvent(pe);\
         console.log('passive-noop:' + (notCanceled && !pe.defaultPrevented));\
         child.addEventListener('mouse', function(e){ var path = e.composedPath(); console.log('mouse:' + (e instanceof MouseEvent) + ':' + e.clientX + ':' + path[0].tagName + ':' + path[1].tagName + ':' + (path[path.length - 1] === window)); });\
         child.dispatchEvent(new MouseEvent('mouse', { bubbles: true, cancelable: true, clientX: 7, clientY: 9, button: 1 }));\
         child.addEventListener('wheel', function(e){ e.preventDefault(); }, { passive: true });\
         var wheel = new MouseEvent('wheel', { bubbles: true, cancelable: true });\
         console.log('passive-wheel:' + (child.dispatchEvent(wheel) && !wheel.defaultPrevented));",
    )
    .expect("events script");

    // ping bubbles child→parent; solo does not reach parent (no bubble); stop is
    // halted at the child; stopImmediatePropagation halts the child's *second*
    // listener (imm-2) AND the bubble to parent (imm-parent), firing only imm-1;
    // a `once` listener fires on the first dispatch only (second is a no-op); a
    // createEvent()+initEvent() event dispatches with the initialized type/bubbles;
    // a {passive:true} listener's preventDefault() is ignored (dispatchEvent
    // returns true, defaultPrevented stays false).
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "child:SPAN",
            "parent:DIV",
            "child-stop",
            "imm-1",
            "once-fired",
            "legacy:legacy:true",
            "passive-noop:true",
            "mouse:true:7:SPAN:DIV:true",
            "passive-wheel:true",
        ]
    );
}

fn document_evaluate_xpath_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;

    let mut rt = Runtime::<E>::new().expect("runtime");
    let src = StaticDocument::parse(
        "<html><body><main id='main'><h1>Title</h1><p class='lede'>Hello <a href='/x'>link</a></p><p>Second</p></main></body></html>",
    );
    rt.load_dom(&src);

    rt.eval(
        "var h = document.evaluate('string(//h1)', document, null, XPathResult.STRING_TYPE, null);\
         console.log('h:' + h.stringValue);\
         var count = document.evaluate('count(//p)', document, null, XPathResult.NUMBER_TYPE, null);\
         console.log('count:' + count.numberValue);\
         var lede = document.evaluate('//p[@class=\"lede\"]', document, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null);\
         console.log('node:' + lede.singleNodeValue.tagName + ':' + lede.singleNodeValue.textContent);\
         var iter = document.evaluate('//a', document, null, XPathResult.ORDERED_NODE_ITERATOR_TYPE, null);\
         console.log('iter:' + iter.iterateNext().tagName + ':' + String(iter.iterateNext()));\
         var main = document.getElementById('main');\
         var link = document.evaluate('//a', document, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;\
         console.log('preceding-main:' + document.evaluate('count(preceding::main)', link, null, XPathResult.NUMBER_TYPE, null).numberValue);\
         console.log('following-main:' + document.evaluate('following::p', main, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null).snapshotLength);\
         console.log('nodes-as-scalar:' + document.evaluate('//a', document, null, XPathResult.BOOLEAN_TYPE, null).booleanValue + ':' + document.evaluate('//a', document, null, XPathResult.STRING_TYPE, null).stringValue);",
    )
    .expect("xpath script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "h:Title",
            "count:2",
            "node:P:Hello link",
            "iter:A:null",
            "preceding-main:0",
            "following-main:0",
            "nodes-as-scalar:true:link",
        ],
    );
}

fn document_evaluate_xpath_adapter_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;

    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));
    rt.eval(r#"
      var host = document.createElement('section');
      host.setAttribute('id', 'target');
      host.innerHTML = '<span>one</span><span>two</span>';
      document.body.appendChild(host);
      var attr = host.getAttributeNode('id');
      var selected = document.evaluate('@id', host, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
      console.log('attr:' + (selected === attr) + ':' + selected.value + ':' + selected.ownerElement.localName);
      attr.__owner = document.body; attr.__ns = 'urn:forged'; attr.__local = 'forged'; attr.__value = 'forged';
      console.log('attr-private:' + (attr.ownerElement === host) + ':' + attr.value);
      var fromAttr = document.evaluate('..', attr, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
      console.log('attr-parent:' + (fromAttr === host));
      host.removeAttribute('id');
      console.log('removed:' + (attr.ownerElement === null) + ':' + attr.value);
      host.setAttribute('id', 'new');
      var replacement = document.evaluate('@id', host, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
      console.log('replacement:' + (replacement !== attr) + ':' + replacement.value);
      var detached = document.createElement('div');
      detached.innerHTML = '<em>free</em>';
      console.log('detached:' + document.evaluate('.//em', detached, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null).snapshotLength);
      var textContext = document.createTextNode('text');
      var commentContext = document.createComment('note');
      console.log('non-element:' + (document.evaluate('self::text()', textContext, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue === textContext) + ':' + (document.evaluate('self::comment()', commentContext, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue === commentContext));
      var looseAttr = document.createAttribute('data-test');
      looseAttr.value = 'loose';
      console.log('loose-attr:' + (document.evaluate('.', looseAttr, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue === looseAttr));
      var template = document.createElement('template');
      document.body.appendChild(template);
      console.log('template-eval:' + document.evaluate('count(.)', template.content, null, XPathResult.NUMBER_TYPE, null).numberValue);
      var guarded = document.createElement('div');
      var guardedAttr = document.createAttribute('data-s');
      guardedAttr.value = 'x';
      guarded.setAttributeNS = guarded.removeAttributeNS = function() {};
      guarded.setAttributeNode(guardedAttr);
      guardedAttr.value = 'y';
      var stored = guarded.getAttribute('data-s');
      guarded.removeAttributeNode(guardedAttr);
      console.log('attr-methods:' + stored + ':' + guarded.hasAttribute('data-s') + ':' + (guardedAttr.ownerElement === null));
      guarded.setAttribute('data-s', 'preserved');
      var sameAttr = guarded.getAttributeNode('data-s');
      guarded.setAttributeNode(sameAttr);
      console.log('attr-same:' + guarded.getAttribute('data-s'));
      var xml = new DOMParser().parseFromString('<Root xmlns:p="urn:test"><p:Child p:flag="yes"/></Root>', 'application/xml');
      xml.__isHtml = true;
      var calls = [];
      var resolve = function(prefix) { calls.push(prefix); return prefix === 'q' ? 'urn:test' : null; };
      var child = document.evaluate('//q:Child', xml, resolve, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
      console.log('xml:' + child.localName + ':' + calls.join(','));
      console.log('xml-case:' + document.evaluate('count(//q:child)', xml, resolve, XPathResult.NUMBER_TYPE, null).numberValue);
      console.log('xml-attr:' + document.evaluate('@q:flag', child, resolve, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue.value);
      var added = false;
      var changingResolver = function(prefix) {
        if (!added) {
          var late = xml.createElementNS('urn:test', 'p:Late');
          xml.documentElement.appendChild(late);
          added = true;
        }
        return prefix === 'q' ? 'urn:test' : null;
      };
      console.log('resolver-mutation:' + document.evaluate('//q:Late', xml, changingResolver, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null).snapshotLength);
      var liveFlag = child.getAttributeNodeNS('urn:test', 'flag');
      var detachResolver = function(prefix) {
        child.removeAttributeNS('urn:test', 'flag');
        return prefix === 'q' ? 'urn:test' : null;
      };
      console.log('resolver-detach:' + (document.evaluate('self::node()[count(../q:Child)=0]', liveFlag, detachResolver, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue === liveFlag) + ':' + (liveFlag.ownerElement === null));
      var moving = document.createElement('ITEM');
      var adoptResolver = function(prefix) {
        xml.adoptNode(moving);
        return prefix === 'q' ? 'http://www.w3.org/1999/xhtml' : null;
      };
      console.log('resolver-adopt-mode:' + document.evaluate('self::q:ITEM', moving, adoptResolver, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null).snapshotLength + ':' + (moving.ownerDocument === xml));
      var resolverMarker = {};
      try { document.evaluate('//q:Child', xml, function() { throw resolverMarker; }, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null); }
      catch (error) { console.log('resolver-throw:' + (error === resolverMarker)); }
      var frame = document.createElement('iframe');
      document.body.appendChild(frame);
      var childDoc = frame.contentDocument;
      childDoc.body.innerHTML = '<div id="foreign"></div>';
      var foreign = childDoc.getElementById('foreign');
      var foreignAttr = foreign.getAttributeNode('id');
      console.log('cross-owner:' + (document.evaluate('@id', foreign, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue === foreignAttr));
      document.body.appendChild(document.adoptNode(foreign));
      console.log('adopted:' + (document.evaluate('@id', foreign, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue === foreignAttr) + ':' + (foreign.ownerDocument === document));
      var iter = document.evaluate('.//span', host, null, XPathResult.ORDERED_NODE_ITERATOR_TYPE, null);
      host.setAttribute('title', 'changed');
      iter.resultType = XPathResult.ORDERED_NODE_SNAPSHOT_TYPE;
      iter._document = xml; iter._version = 'forged';
      var invalid = iter.invalidIteratorState;
      try { iter.iterateNext(); console.log('iterator:' + invalid + ':no-error'); }
      catch (error) { console.log('iterator:' + invalid + ':' + error.name); }
      var quietIter = document.evaluate('.//span', host, null, XPathResult.ORDERED_NODE_ITERATOR_TYPE, null);
      xml.documentElement.setAttribute('extra', 'changed');
      console.log('iterator-other-doc:' + quietIter.invalidIteratorState);
      var oldGet = WeakMap.prototype.get, oldHas = WeakMap.prototype.has, oldSet = WeakMap.prototype.set;
      var oldSetHas = WeakSet.prototype.has;
      try {
        WeakMap.prototype.get = WeakMap.prototype.has = WeakMap.prototype.set = function() { throw new Error('patched WeakMap'); };
        WeakSet.prototype.has = function() { throw new Error('patched WeakSet'); };
        console.log('private-maps:' + (document.evaluate('.', looseAttr, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue === looseAttr));
      } finally {
        WeakMap.prototype.get = oldGet; WeakMap.prototype.has = oldHas; WeakMap.prototype.set = oldSet;
        WeakSet.prototype.has = oldSetHas;
      }
    "#).expect("xpath adapter script");
    rt.eval("var nativeIter = document.evaluate('.//span', host, null, XPathResult.ORDERED_NODE_ITERATOR_TYPE, null);")
        .expect("native iterator setup");
    {
        let host = rt.host();
        let mut host = host.borrow_mut();
        let dom = &mut host.dom;
        let mut stack = vec![dom.document()];
        let mut target = None;
        while let Some(node) = stack.pop() {
            if dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some("new") {
                target = Some(node);
                break;
            }
            stack.extend(dom.dom_children(node));
        }
        let target = target.expect("XPath host element");
        dom.set_attribute(target, QualName::new(None, Namespace::from(""), LocalName::from("title")), "native");
    }
    rt.eval("console.log('iterator-native:' + nativeIter.invalidIteratorState);")
        .expect("native iterator check");
    assert_eq!(rt.host().borrow().console, vec![
        "attr:true:target:section",
        "attr-private:true:target",
        "attr-parent:true",
        "removed:true:target",
        "replacement:true:new",
        "detached:1",
        "non-element:true:true",
        "loose-attr:true",
        "template-eval:1",
        "attr-methods:y:false:true",
        "attr-same:preserved",
        "xml:Child:q",
        "xml-case:0",
        "xml-attr:yes",
        "resolver-mutation:1",
        "resolver-detach:true:true",
        "resolver-adopt-mode:0:true",
        "resolver-throw:true",
        "cross-owner:true",
        "adopted:true:true",
        "iterator:true:InvalidStateError",
        "iterator-other-doc:false",
        "private-maps:true",
        "iterator-native:true",
    ]);
}

/// The **native dispatch entry** (`Runtime::dispatch_event`): the host hands a
/// raw NodeId (as a `hit_test` would) and an event type, and the runtime fires
/// the node's listeners with real propagation — the input → event bridge with no
/// script-side `dispatchEvent` call. `preventDefault` in a listener surfaces to
/// the caller as `false` (the host suppresses the default action). Twin of the
/// JS-column `dom_node_events_work`; same contract, different entry point.
fn dispatch_event_fires_a_listener<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "document.addEventListener('click', function(){ console.log('clicked'); });\
         document.addEventListener('cancelme', function(e){ e.preventDefault(); });",
    )
    .expect("listener script");

    // The host's target: the document node's raw id (stands in for a hit-test).
    let root = rt.host().borrow().dom.document().raw();

    // A click runs the listener; with no preventDefault the default may proceed.
    let proceed = rt.dispatch_event(root, "click").expect("dispatch click");
    assert!(proceed);
    assert_eq!(rt.host().borrow().console, vec!["clicked"]);

    // A listener calling preventDefault surfaces as `false` to the host.
    let proceed = rt
        .dispatch_event(root, "cancelme")
        .expect("dispatch cancelme");
    assert!(!proceed);
}

#[test]
fn dispatch_event_fires_a_listener_on_boa() {
    dispatch_event_fires_a_listener::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dispatch_event_fires_a_listener_on_nova() {
    dispatch_event_fires_a_listener::<script_engine_nova::NovaEngine>();
}

#[test]
fn dom_prototype_dispatch_on_boa() {
    dom_prototype_dispatch_works::<script_engine_boa::BoaEngine>();
}

#[test]
fn dom_node_events_on_boa() {
    dom_node_events_work::<script_engine_boa::BoaEngine>();
}

#[test]
fn document_evaluate_xpath_on_boa() {
    document_evaluate_xpath_works::<script_engine_boa::BoaEngine>();
    document_evaluate_xpath_adapter_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_node_events_on_nova() {
    dom_node_events_work::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn document_evaluate_xpath_on_nova() {
    document_evaluate_xpath_works::<script_engine_nova::NovaEngine>();
    document_evaluate_xpath_adapter_works::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_prototype_dispatch_on_nova() {
    dom_prototype_dispatch_works::<script_engine_nova::NovaEngine>();
}

#[test]
fn dom_identity_on_boa() {
    dom_identity_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_identity_on_nova() {
    dom_identity_works::<script_engine_nova::NovaEngine>();
}

#[test]
fn dom_read_surface_on_boa() {
    dom_read_surface_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_construction_on_nova() {
    dom_construction_works::<script_engine_nova::NovaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_read_surface_on_nova() {
    dom_read_surface_works::<script_engine_nova::NovaEngine>();
}

/// DOMException-throwing on bad input (Lane C item 2), against any backend:
/// invalid names on createElement/setAttribute → InvalidCharacterError, NS
/// validation → NamespaceError, hierarchy cycles → HierarchyRequestError, and
/// createElement lowercases in an HTML document.
fn dom_throwing_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<html><body><div id='p'></div></body></html>",
    ));

    rt.eval(
        "function thrown(fn){ try { fn(); return 'no-throw'; } catch(e){ return (e && e.name) || 'err'; } }\
         console.log(thrown(function(){ document.createElement('1foo'); }));\
         console.log(thrown(function(){ document.createElement('f<oo'); }));\
         console.log(document.createElement('DIV').localName);\
         console.log(document.createElement(':foo').localName);\
         console.log(thrown(function(){ document.getElementById('p').setAttribute('a b', 'x'); }));\
         console.log(thrown(function(){ document.createElementNS(null, 'p:q'); }));\
         console.log(thrown(function(){ document.createElementNS('urn:x', 'a:b:c'); }));\
         console.log(document.createElementNS('urn:x', 'a:b').tagName);\
         var p = document.getElementById('p'); var c = document.createElement('span'); p.appendChild(c);\
         console.log(thrown(function(){ c.appendChild(p); }));\
         console.log(thrown(function(){ p.appendChild(p); }));",
    )
    .expect("throwing script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "InvalidCharacterError", // createElement('1foo')
            "no-throw",              // createElement('f<oo'): valid element local name (DOM name validation relaxed, WPT Document-createElement)
            "div",                   // createElement('DIV') lowercases
            ":foo",                  // ':foo' is a valid Name, not lowercased away
            "InvalidCharacterError", // setAttribute('a b', ...)
            "NamespaceError",        // createElementNS(null, 'p:q') — prefix needs ns
            "no-throw",              // 'a:b:c': prefix 'a', local name 'b:c' (WPT Document-createElementNS 'f::oo')
            "a:b",                   // valid NS element, tagName not upper (non-HTML ns)
            "HierarchyRequestError", // c.appendChild(p) — p is ancestor of c
            "HierarchyRequestError", // p.appendChild(p) — self
        ],
    );
}

#[test]
fn dom_throwing_on_boa() {
    dom_throwing_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dom_throwing_on_nova() {
    dom_throwing_works::<script_engine_nova::NovaEngine>();
}

/// The checked-in interface table must match a fresh run of the generator over
/// the vendored WPT WebIDL. Regenerate with
/// `cargo run -p genet-idl-interface-table`.
#[test]
fn generated_table_is_current() {
    let wpt = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt/tests");
    let fresh = genet_idl_interface_table::generate(&wpt).expect("generate interface table");
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("dom/html_interfaces_generated.rs");
    let current = std::fs::read_to_string(&path).expect("read generated table");
    let (interfaces, attributes, shapes) = html_interfaces::table_size();
    assert!(
        interfaces >= 72 && attributes >= 338 && shapes >= 41,
        "generated table shrank: {interfaces} interfaces, {attributes} reflected attributes, {shapes} shapes"
    );
    assert_eq!(
        current.replace("\r\n", "\n"),
        fresh,
        "{} is stale; rerun `cargo run -p genet-idl-interface-table`",
        path.display()
    );
}

fn option_label_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      const option = document.createElement('option');
      option.appendChild(document.createTextNode('  First\t'));
      const span = document.createElement('span'); span.textContent = ' second  ';
      option.appendChild(span);
      const script = document.createElement('script'); script.textContent = 'ignored'; option.appendChild(script);
      console.log(JSON.stringify([option.label, option.text, option.value]));
      span.textContent = ' changed\n text '; console.log(JSON.stringify(option.label));
      option.label = ''; console.log(JSON.stringify([option.label, option.getAttribute('label')]));
      option.label = '  '; console.log(JSON.stringify(option.label));
      option.label = 42; console.log(JSON.stringify([option.label, option.getAttribute('label')]));
      option.removeAttribute('label'); console.log(JSON.stringify(option.label));
      option.setAttributeNS('urn:test', 'label', 'foreign');
      console.log(JSON.stringify(option.label));
      option.label = 'native'; console.log(JSON.stringify([option.getAttributeNS('urn:test', 'label'), option.getAttributeNS(null, 'label')]));
      try { option.label = Symbol('x'); } catch (e) { console.log(e.name); }
      const descriptor = Object.getOwnPropertyDescriptor(HTMLOptionElement.prototype, 'label');
      try { descriptor.set.call(document.createElement('div'), 'x'); } catch (e) { console.log(e.name); }
    "#).expect("option label script");
    assert_eq!(rt.host().borrow().console, vec![
        r#"["First second","First second","First second"]"#,
        r#""First changed text""#,
        r#"["",""]"#,
        r#""  ""#,
        r#"["42","42"]"#,
        r#""First changed text""#,
        r#""First changed text""#,
        r#"["foreign","native"]"#,
        "TypeError",
        "TypeError",
    ]);
}

#[test]
fn option_label_on_boa() {
    option_label_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn option_label_on_nova() {
    option_label_works::<script_engine_nova::NovaEngine>();
}

fn form_control_live_state_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      const input=document.createElement('input');
      input.defaultValue='authored'; input.value='edited';
      console.log(input.value + ':' + input.defaultValue + ':' + input.getAttribute('value'));
      input.defaultValue='later'; console.log(input.value);
      const copy=input.cloneNode(); console.log(copy.value + ':' + copy.defaultValue);
      const textarea=document.createElement('textarea');
      textarea.defaultValue='original'; textarea.value='one\r\ntwo';
      console.log(textarea.value.replace(/\n/g,'|') + ':' + textarea.textContent);
      console.log(textarea.cloneNode(true).value.replace(/\n/g,'|'));
      input.value='A😀B'; input.setSelectionRange(1,3,'backward');
      console.log(input.selectionStart + ':' + input.selectionEnd + ':' + input.selectionDirection);
      input.setRangeText('x',1,3,'select'); console.log(input.value + ':' + input.selectionStart + ':' + input.selectionEnd);
      const check=document.createElement('input'); check.type='checkbox'; check.checked=true;
      console.log(check.value + ':' + check.checked + ':' + check.defaultChecked);
      const file=document.createElement('input'); file.type='file';
      try { file.value='not allowed'; } catch(error) { console.log(error.name); }
      const form=document.createElement('form'); form.appendChild(input); form.reset();
      console.log(input.value + ':' + input.defaultValue);
      input.value='again'; form.addEventListener('reset', event=>event.preventDefault());
      form.reset(); console.log(input.value);
      const destination=document.implementation.createHTMLDocument('destination');
      destination.adoptNode(input); console.log(input.value + ':' + input.defaultValue);
      const number=document.createElement('input'); number.type='number'; number.value='42';
      console.log(String(number.selectionStart));
      try { number.setSelectionRange(0,1); } catch(error) { console.log(error.name); }
    "#).expect("form state script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "edited:authored:authored",
            "edited",
            "edited:later",
            "one|two:original",
            "one|two",
            "1:3:backward",
            "AxB:1:2",
            "on:true:false",
            "InvalidStateError",
            "later:later",
            "again",
            "again:later",
            "null",
            "InvalidStateError",
        ]
    );
}

#[test]
fn form_control_live_state_on_boa() {
    form_control_live_state_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn form_control_live_state_on_nova() {
    form_control_live_state_works::<script_engine_nova::NovaEngine>();
}

fn form_validation_live_flags_and_invalid_events_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&genet_static_dom::StaticDocument::parse(
        "<html><body></body></html>",
    ));
    rt.eval(r#"
      const form = document.createElement('form'); form.id = 'validation-owner'; document.body.appendChild(form);
      const first = document.createElement('input'); first.required = true; first.id = 'first';
      const outside = document.createElement('input'); outside.required = true; outside.id = 'outside';
      outside.setAttribute('form', form.id); form.appendChild(first); document.body.appendChild(outside);
      const validity = first.validity;
      console.log((validity === first.validity) + ' ' + validity.valueMissing + ' ' + validity.valid);
      first.value = 'filled'; console.log(validity.valueMissing + ' ' + validity.valid);
      first.value = '';
      const seen = [];
      form.addEventListener('invalid', event => seen.push('bubble'));
      [first, outside].forEach(control => control.addEventListener('invalid', event => {
        seen.push(control.id + ':' + event.isTrusted + ':' + event.bubbles + ':' + event.cancelable);
        event.preventDefault();
      }));
      first.dispatchEvent = function() { throw new Error('author replacement'); };
      console.log(form.checkValidity() + ' ' + seen.join(','));
      first.setCustomValidity('retained'); console.log(first.validationMessage);
      first.disabled = true;
      console.log(first.willValidate + ' ' + validity.customError + ' ' + first.checkValidity());
      console.log(first.validationMessage === '');
      try { new ValidityState(); } catch (error) { console.log(error.name); }
      try { Object.getOwnPropertyDescriptor(ValidityState.prototype, 'valid').get.call({}); }
      catch (error) { console.log(error.name); }
      const textarea = document.createElement('textarea');
      const inputPrototype = HTMLInputElement.prototype;
      const attempts = [
        () => inputPrototype.checkValidity.call(textarea),
        () => inputPrototype.reportValidity.call(textarea),
        () => inputPrototype.setCustomValidity.call(textarea, 'wrong interface'),
        () => Object.getOwnPropertyDescriptor(inputPrototype, 'validity').get.call(textarea),
        () => Object.getOwnPropertyDescriptor(inputPrototype, 'willValidate').get.call(textarea),
        () => Object.getOwnPropertyDescriptor(inputPrototype, 'validationMessage').get.call(textarea),
        () => Object.getOwnPropertyDescriptor(inputPrototype, 'form').get.call(textarea),
        () => HTMLFormElement.prototype.checkValidity.call(first)
      ];
      console.log(attempts.map(attempt => {
        try { attempt(); return 'accepted'; } catch (error) { return error.name; }
      }).join(','));
      first.disabled = false; first.setCustomValidity(''); seen.length = 0;
      first.addEventListener('invalid', () => { outside.value = 'fixed during dispatch'; });
      console.log(form.checkValidity() + ' ' + seen.join(',') + ' ' + outside.validity.valid);
    "#).expect("validation script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true true false",
            "false true",
            "false first:true:false:true,outside:true:false:true",
            "retained",
            "false true true",
            "true",
            "TypeError",
            "TypeError",
            "TypeError,TypeError,TypeError,TypeError,TypeError,TypeError,TypeError,TypeError",
            "false first:true:false:true,outside:true:false:true true",
        ]
    );
}

fn validation_reports_use_native_queue_and_replaceable_catalog_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&genet_static_dom::StaticDocument::parse(
        "<html><body></body></html>",
    ));
    let mut catalog = crate::ValidationMessageCatalog::default();
    catalog.value_missing = "Localized required message".into();
    rt.set_validation_message_catalog(catalog);
    rt.eval(
        r#"
      const form = document.createElement('form'); document.body.appendChild(form);
      const first = document.createElement('input'); first.required = true;
      const second = document.createElement('input'); second.required = true;
      const third = document.createElement('input'); third.required = true;
      form.append(first, second, third);
      console.log(first.validationMessage);
      console.log(first.reportValidity());
      first.addEventListener('invalid', event => event.preventDefault());
      second.setCustomValidity('author text stays exact');
      console.log(form.reportValidity());
      console.log(second.validationMessage);
      console.log(form.checkValidity());
      second.addEventListener('invalid', event => event.preventDefault());
      third.addEventListener('invalid', event => event.preventDefault());
      console.log(form.reportValidity());
    "#,
    )
    .expect("validation report script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "Localized required message",
            "false",
            "false",
            "author text stays exact",
            "false",
            "false",
        ]
    );

    let reports = rt.take_validation_reports();
    assert_eq!(reports.len(), 2, "individual + first unhandled form report");
    assert_eq!(reports[0].message, "Localized required message");
    assert_eq!(reports[1].message, "author text stays exact");
    assert!(reports.iter().all(|report| report.realm == rt.top_realm()));
    assert!(
        rt.take_validation_reports().is_empty(),
        "drain is destructive"
    );
}

#[test]
fn validation_reports_use_native_queue_and_replaceable_catalog_on_boa() {
    validation_reports_use_native_queue_and_replaceable_catalog_works::<script_engine_boa::BoaEngine>(
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn validation_reports_use_native_queue_and_replaceable_catalog_on_nova() {
    validation_reports_use_native_queue_and_replaceable_catalog_works::<
        script_engine_nova::NovaEngine,
    >();
}

fn validation_catalog_is_agent_wide_and_borrowed_report_routes_to_owner_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    let mut catalog = crate::ValidationMessageCatalog::default();
    catalog.value_missing = "Shared realm wording".into();
    rt.set_validation_message_catalog(catalog);
    rt.load_dom(&genet_static_dom::StaticDocument::parse(
        "<html><body><iframe id='frame'></iframe></body></html>",
    ));
    rt.eval(
        r#"
      const childWindow = frame.contentWindow;
      const childDocument = frame.contentDocument;
      childDocument.body.innerHTML = '<input id="required" required>';
      const childControl = childDocument.getElementById('required');
      console.log(childControl.validationMessage);
      console.log(HTMLInputElement.prototype.reportValidity.call(childControl));
    "#,
    )
    .expect("borrowed child report script");
    assert_eq!(
        rt.host().borrow().console,
        vec!["Shared realm wording", "false"]
    );
    let reports = rt.take_validation_reports();
    assert_eq!(reports.len(), 1);
    assert_ne!(reports[0].realm, rt.top_realm());
    assert_eq!(reports[0].message, "Shared realm wording");
}

fn validation_reports_preserve_cross_realm_enqueue_order_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&genet_static_dom::StaticDocument::parse(
        "<html><body><iframe id='frame'></iframe></body></html>",
    ));
    rt.eval(r#"
      const child = frame.contentDocument;
      child.body.innerHTML = '<input id="a" required><input id="b" required>';
      const a = child.getElementById('a'), b = child.getElementById('b');
      const topControl = document.createElement('input'); topControl.required = true; document.body.appendChild(topControl);
      a.setCustomValidity('child first'); topControl.setCustomValidity('top second'); b.setCustomValidity('child third');
      a.reportValidity(); topControl.reportValidity(); b.reportValidity();
    "#).expect("interleaved report script");
    let reports = rt.take_validation_reports();
    assert_eq!(
        reports
            .iter()
            .map(|report| report.message.as_str())
            .collect::<Vec<_>>(),
        vec!["child first", "top second", "child third"]
    );
    assert_ne!(reports[0].realm, reports[1].realm);
    assert_eq!(reports[0].realm, reports[2].realm);
}

#[test]
fn validation_reports_preserve_cross_realm_enqueue_order_on_boa() {
    validation_reports_preserve_cross_realm_enqueue_order_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn validation_reports_preserve_cross_realm_enqueue_order_on_nova() {
    validation_reports_preserve_cross_realm_enqueue_order_works::<script_engine_nova::NovaEngine>();
}

#[test]
fn validation_catalog_is_agent_wide_and_borrowed_report_routes_to_owner_on_boa() {
    validation_catalog_is_agent_wide_and_borrowed_report_routes_to_owner_works::<
        script_engine_boa::BoaEngine,
    >();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn validation_catalog_is_agent_wide_and_borrowed_report_routes_to_owner_on_nova() {
    validation_catalog_is_agent_wide_and_borrowed_report_routes_to_owner_works::<
        script_engine_nova::NovaEngine,
    >();
}

#[test]
fn form_validation_live_flags_and_invalid_events_on_boa() {
    form_validation_live_flags_and_invalid_events_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn form_validation_live_flags_and_invalid_events_on_nova() {
    form_validation_live_flags_and_invalid_events_works::<script_engine_nova::NovaEngine>();
}

fn validity_selectors_preserve_native_no_form_owner<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&genet_static_dom::StaticDocument::parse(
        "<html><body></body></html>",
    ));
    rt.eval(r#"
      const blocker = document.createElement('div'); blocker.id = 'other';
      const first = document.createElement('form'); first.id = 'owner';
      const second = document.createElement('form'); second.id = 'owner';
      const control = document.createElement('input'); control.required = true;
      control.setAttribute('form', 'owner');
      [blocker, first, second, control].forEach(node => document.body.appendChild(node));
      function read() {
        console.log((control.form === first) + ':' + first.matches(':invalid') + ':' + second.matches(':valid'));
      }
      read();
      blocker.id = 'owner';
      console.log((control.form === null) + ':' + first.matches(':valid') + ':' + second.matches(':valid') + ':' + first.checkValidity());
      blocker.id = 'other'; read();
    "#).expect("native form ownership selectors");
    assert_eq!(
        rt.host().borrow().console,
        vec!["true:true:true", "true:true:true:true", "true:true:true"]
    );
}

#[test]
fn validity_selectors_preserve_native_no_form_owner_on_boa() {
    validity_selectors_preserve_native_no_form_owner::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn validity_selectors_preserve_native_no_form_owner_on_nova() {
    validity_selectors_preserve_native_no_form_owner::<script_engine_nova::NovaEngine>();
}

fn select_validation_reads_live_selectedness<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        r#"
      const select = document.createElement('select'); select.required = true;
      const placeholder = document.createElement('option'); placeholder.value = '';
      const choice = document.createElement('option'); choice.value = 'chosen';
      select.appendChild(placeholder); select.appendChild(choice);
      const validity = select.validity;
      console.log(select.selectedIndex + ':' + validity.valueMissing);
      choice.selected = true;
      console.log(select.value + ':' + validity.valueMissing);
      choice.selected = false;
      console.log(select.selectedIndex + ':' + validity.valueMissing);
      select.selectedIndex = -1;
      console.log(select.selectedIndex + ':' + validity.valueMissing);
      select.size = 2; choice.selected = true; choice.selected = false;
      console.log(select.selectedIndex + ':' + validity.valueMissing);
      const fresh = document.createElement('option'); fresh.value = 'front'; fresh.selected = true;
      choice.selected = true; select.insertBefore(fresh, placeholder);
      console.log(select.value + ':' + choice.selected + ':' + validity.valueMissing);
    "#,
    )
    .expect("select validity script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "0:true",
            "chosen:false",
            "0:true",
            "-1:true",
            "-1:true",
            "front:false:false",
        ]
    );
}

#[test]
fn select_validation_selectedness_on_boa() {
    select_validation_reads_live_selectedness::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn select_validation_selectedness_on_nova() {
    select_validation_reads_live_selectedness::<script_engine_nova::NovaEngine>();
}

fn custom_validity_message_uses_domstring_conversion<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        r#"
      const control = document.createElement('input');
      const wrongReceiver = document.createElement('div');
      const originalString = String;
      globalThis.String = function() { throw new Error('author String replacement'); };
      let conversions = 0;
      const message = { toString() { conversions++; return 'one\r\ntwo'; } };
      control.setCustomValidity(message);
      console.log(control.validationMessage.replace(/\n/g, '|') + ':' + conversions);
      try { control.setCustomValidity(Symbol('invalid')); }
      catch (error) { console.log(error.name); }
      console.log(control.validationMessage.replace(/\n/g, '|'));
      const sentinel = new Error('conversion sentinel');
      try { control.setCustomValidity({ toString() { throw sentinel; } }); }
      catch (error) { console.log(error === sentinel); }
      try { HTMLInputElement.prototype.setCustomValidity.call(wrongReceiver, message); }
      catch (error) { console.log(error.name + ':' + conversions); }
      globalThis.String = originalString;
    "#,
    )
    .expect("custom message conversion script");
    assert_eq!(
        rt.host().borrow().console,
        vec!["one|two:1", "TypeError", "one|two", "true", "TypeError:1"]
    );
}

#[test]
fn custom_validity_domstring_conversion_on_boa() {
    custom_validity_message_uses_domstring_conversion::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn custom_validity_domstring_conversion_on_nova() {
    custom_validity_message_uses_domstring_conversion::<script_engine_nova::NovaEngine>();
}

fn form_invalid_event_trust_and_author_overrides_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        r#"
      const control = document.createElement('input'); control.required = true;
      const originalEvent = Event, prototype = originalEvent.prototype;
      const fields = ['type', 'bubbles', 'cancelable', 'composed', 'defaultPrevented',
        '__canceled', 'eventPhase', 'target', 'currentTarget', 'srcElement',
        '__initialized', '__dispatch', '__stop', '__stopImmediate', '__inPassive',
        '__eid', 'isTrusted'];
      const previous = fields.map(key => Object.getOwnPropertyDescriptor(prototype, key));
      let retained;
      const seen = [];
      control.addEventListener('invalid', event => {
        retained = event; seen.push('node:' + event.isTrusted);
      });
      window.addEventListener('invalid', event => { seen.push('window:' + event.isTrusted); });
      try {
        window.Event = function() { throw new Error('authored Event constructor'); };
        fields.forEach(key => Object.defineProperty(prototype, key, { configurable: true,
          get() { throw new Error('authored event getter ' + key); },
          set() { throw new Error('authored event setter ' + key); }
        }));
        console.log(control.checkValidity() + ' ' + (retained instanceof originalEvent));
      } finally {
        window.Event = originalEvent;
        fields.forEach((key, index) => {
          if (previous[index]) Object.defineProperty(prototype, key, previous[index]);
          else delete prototype[key];
        });
      }
      Node.prototype.dispatchEvent.call(control, retained);
      control.checkValidity(); window.dispatchEvent(retained);
      control.checkValidity(); EventTarget.prototype.dispatchEvent.call(window, retained);
      control.checkValidity(); retained.initEvent('invalid', false, true);
      seen.push('initialized:' + retained.isTrusted);
      console.log(seen.join(','));
    "#,
    )
    .expect("trusted invalid events");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "false true",
            "node:true,node:false,node:true,window:false,node:true,window:false,node:true,initialized:false",
        ]
    );
}

#[test]
fn form_invalid_event_trust_and_author_overrides_on_boa() {
    form_invalid_event_trust_and_author_overrides_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn form_invalid_event_trust_and_author_overrides_on_nova() {
    form_invalid_event_trust_and_author_overrides_works::<script_engine_nova::NovaEngine>();
}

fn form_control_owner_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(r#"
      const container=document.createElement('section'); document.appendChild(container);
      const blocker=document.createElement('div'); blocker.id='duplicate';
      const later=document.createElement('form'); later.id='duplicate';
      const outside=document.createElement('input'); outside.setAttribute('form','duplicate');
      container.append(blocker,later,outside);
      console.log(outside.form === null);
      blocker.remove(); console.log(outside.form === later);
      const detached=document.createElement('form');
      const child=document.createElement('textarea'); child.setAttribute('form','missing');
      detached.appendChild(child); console.log(child.form === detached);
      container.appendChild(detached); console.log(child.form === null);
      const host=document.createElement('div'); container.appendChild(host);
      const shadow=host.attachShadow({mode:'open'});
      const shadowInput=document.createElement('input'); shadowInput.setAttribute('form','duplicate');
      shadow.appendChild(shadowInput); console.log(shadowInput.form === null);
      const shadowForm=document.createElement('form'); shadowForm.id='duplicate';
      shadow.appendChild(shadowForm); console.log(shadowInput.form === shadowForm);
      shadowInput.defaultValue='shadow-default'; shadowInput.value='edited';
      shadowForm.reset(); console.log(shadowInput.value);
      console.log('textLength' in outside);
      child.value='A😀B'; console.log(child.textLength);
    "#).expect("form owner script");
    assert_eq!(
        rt.host().borrow().console,
        vec![
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "shadow-default",
            "false",
            "4"
        ]
    );
}

#[test]
fn form_control_owner_on_boa() {
    form_control_owner_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn form_control_owner_on_nova() {
    form_control_owner_works::<script_engine_nova::NovaEngine>();
}

/// Shape facts the generated table must carry: interfaces the hand table never
/// had, an interface without `[HTMLConstructor]`, a readonly reflected
/// attribute, a named constructor, and the unknown-element fallback.
fn generated_interface_shape_works<E: ScriptEngine>() {
    use genet_static_dom::StaticDocument;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));

    rt.eval(
        "function thrown(fn){ try { fn(); return 'no-throw'; } catch(e){ return e.name; } }\
         console.log(typeof HTMLUnknownElement + ',' + typeof HTMLPictureElement + ',' + typeof HTMLFontElement + ',' + typeof HTMLFrameSetElement);\
         console.log(thrown(function(){ new HTMLUnknownElement(); }) + ',' + thrown(function(){ new HTMLDivElement(); }));\
         console.log(String(document.createElement('xxx') instanceof HTMLUnknownElement) + ',' + String(document.createElement('abbr') instanceof HTMLUnknownElement));\
         console.log(Object.prototype.toString.call(document.createElement('div')));\
         var a = document.createElement('a');\
         a.relList = 'noopener';         console.log(typeof a.relList + ',' + a.getAttribute('rel'));\
         console.log(typeof Image + ',' + String(new Image(4, 6) instanceof HTMLImageElement) + ',' + new Image(4, 6).getAttribute('width'));\
         console.log(typeof Attr + ',' + typeof Range + ',' + typeof NamedNodeMap);",
    )
    .expect("generated interface shape script");

    assert_eq!(
        rt.host().borrow().console,
        vec![
            "function,function,function,function",
            "TypeError,TypeError",
            "true,false",
            "[object HTMLDivElement]",
            "object,noopener",
            "function,true,4",
            "function,function,function",
        ],
    );
}

#[test]
fn generated_interface_shape_on_boa() {
    generated_interface_shape_works::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn generated_interface_shape_on_nova() {
    generated_interface_shape_works::<script_engine_nova::NovaEngine>();
}

// ---------------------------------------------------------------------------
// Reflector identity: wrapper liveness follows node reachability
// (design_docs/archive_docs/2026-12-07/2026-09-07_reflector_identity_plan.md).
//
// Every wrapper has an opaque root, the root of its node's tree, and is alive
// while that root is. A document is always alive, so a connected node's wrapper
// - and every listener, handler, expando and custom-element state hung on it -
// lives as long as its document. A detached subtree's wrappers live as long as
// script holds any one of them. Nothing is kept for a node script never touched.
// ---------------------------------------------------------------------------

/// A listener registered without holding the element still fires after a
/// collection. The scoping document's harness-free reproducer, verbatim; it
/// failed on both engines before the opaque-root policy.
fn listener_survives_gc<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "var d = document.createElement('div');\
         d.setAttribute('id','t');\
         document.appendChild(d);\
         d = null;\
         globalThis.hits = 0;\
         document.getElementById('t').addEventListener('click', function(){ globalThis.hits++; });",
    )
    .expect("register");
    rt.run_microtasks();
    let _ = rt.collect_garbage();
    rt.eval(
        "document.getElementById('t').dispatchEvent(new Event('click'));\
         console.log('hits:' + String(globalThis.hits));",
    )
    .expect("dispatch");
    assert_eq!(rt.host().borrow().console[0], "hits:1");
}

/// WebIDL: one JS object per platform object per realm. A connected node held by
/// nobody must hand back the *same* wrapper across a collection.
fn connected_wrapper_identity_survives_gc<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "var d = document.createElement('div');\
         d.setAttribute('id','t');\
         document.appendChild(d);\
         d = null;\
         globalThis.first = document.getElementById('t');",
    )
    .expect("setup");
    rt.run_microtasks();
    // `first` is a global, so it is script-reachable; the identity question is
    // whether a *second* lookup after a collection is the same object. Drop it to
    // make the question honest, and keep only a marker on the wrapper.
    rt.eval("globalThis.first.__mark = 'a'; globalThis.first = null;")
        .expect("mark");
    let rooted_before = rt.rooted_reflector_count();
    let _ = rt.collect_garbage();
    rt.eval(
        "var again = document.getElementById('t');\
         console.log('mark:' + String(again.__mark));\
         console.log('same:' + String(document.getElementById('t') === again));",
    )
    .expect("re-read");
    let host = rt.host();
    let console = &host.borrow().console;
    assert_eq!(console[0], "mark:a", "expando lost across a collection");
    assert_eq!(console[1], "same:true");
    assert!(
        rooted_before > 0,
        "the connected node's reflector was never rooted"
    );
}

/// A user `WeakMap` keyed on an element survives a collection: the element the
/// key was taken from is still the same object afterwards, so the entry is still
/// found. This is the observable that no amount of re-registration can paper over.
fn user_weakmap_key_survives_gc<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "var d = document.createElement('div');\
         d.setAttribute('id','t');\
         document.appendChild(d);\
         d = null;\
         globalThis.wm = new WeakMap();\
         globalThis.wm.set(document.getElementById('t'), 'kept');",
    )
    .expect("setup");
    rt.run_microtasks();
    let _ = rt.collect_garbage();
    rt.eval("console.log('wm:' + String(globalThis.wm.get(document.getElementById('t'))));")
        .expect("read back");
    assert_eq!(rt.host().borrow().console[0], "wm:kept");
}

/// Force the raw reflector's weak cache entry to become stale between turns,
/// then make the next policy tick observe a registered autonomous custom
/// element. The constructor is armed only after the legitimate createElement
/// call: any invocation from GC bookkeeping is author code escaping the policy.
fn census_p1_create_element_policy_does_not_reenter_constructor<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "globalThis.calls = 0; globalThis.armed = false;\
         class CensusP1 extends HTMLElement {\
           constructor() { super(); calls++; if (armed) throw { from: 'gc-policy' }; }\
         }\
         customElements.define('census-p1-element', CensusP1);\
         var node = document.createElement('census-p1-element');\
         if (calls !== 1) throw new Error('unexpected createElement count: ' + calls);",
    )
    .expect("create detached autonomous custom element");
    rt.eval("node = null; armed = true;")
        .expect("release autonomous custom element");
    rt.engine.force_gc();
    let _ = rt.collect_garbage();
    rt.eval("console.log(String(calls));")
        .expect("read autonomous custom element constructor count");
    assert_eq!(
        rt.host().borrow().console.last().map(String::as_str),
        Some("1")
    );
}

/// Customized built-ins follow the same policy constraint through the
/// createElement(options) branch used by P2.
fn census_p2_customized_builtin_policy_does_not_reenter_constructor<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "globalThis.calls = 0; globalThis.armed = false;\
         class CensusP2 extends HTMLDivElement {\
           constructor() { super(); calls++; if (armed) throw { from: 'gc-policy' }; }\
         }\
         customElements.define('census-p2-element', CensusP2, { extends: 'div' });\
         var node = document.createElement('div', { is: 'census-p2-element' });\
         if (calls !== 1) throw new Error('unexpected createElement count: ' + calls);",
    )
    .expect("create detached customized built-in");
    rt.eval("node = null; armed = true;")
        .expect("release customized built-in");
    rt.engine.force_gc();
    let _ = rt.collect_garbage();
    rt.eval("console.log(String(calls));")
        .expect("read customized built-in constructor count");
    assert_eq!(
        rt.host().borrow().console.last().map(String::as_str),
        Some("1")
    );
}

/// Cloning a custom element legitimately invokes its constructor once. A later
/// policy pass over a stale clone reflector must not try to upgrade it again.
fn census_p3_clone_node_policy_does_not_reenter_constructor<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "globalThis.calls = 0; globalThis.armed = false;\
         class CensusP3 extends HTMLElement {\
           constructor() { super(); calls++; if (armed) throw { from: 'gc-policy' }; }\
         }\
         customElements.define('census-p3-element', CensusP3);\
         globalThis.original = document.createElement('census-p3-element');\
         globalThis.clone = original.cloneNode(false);\
         if (calls !== 2) throw new Error('unexpected cloneNode count: ' + calls);",
    )
    .expect("create and clone autonomous custom element");
    rt.eval("original = null; clone = null; armed = true;")
        .expect("release cloned custom elements");
    rt.engine.force_gc();
    let _ = rt.collect_garbage();
    rt.eval("console.log(String(calls));")
        .expect("read clone constructor count");
    assert_eq!(
        rt.host().borrow().console.last().map(String::as_str),
        Some("2")
    );
}

/// A parser-created candidate whose first upgrade throws is still an author
/// callback boundary. Rebuilding its released raw wrapper during GC must not
/// invoke that constructor a second time.
fn census_p4_parser_upgrade_policy_does_not_reenter_constructor<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.parse_document_interleaved(
        "<!doctype html><body><census-p4-element></census-p4-element></body>",
        &NoScriptLoader,
    );
    rt.eval(
        "globalThis.calls = 0; globalThis.armed = false; globalThis.initialCaught = false;\
         class CensusP4 extends HTMLElement {\
           constructor() { super(); calls++;\
             if (calls === 1) throw new TypeError('expected initial parser upgrade failure');\
             if (armed) throw { from: 'gc-policy' };\
           }\
         }\
         var node = document.querySelector('census-p4-element');\
         try { customElements.define('census-p4-element', CensusP4); }\
         catch (e) { if (e && e.message === 'expected initial parser upgrade failure') initialCaught = true; else throw e; }\
         if (!initialCaught || calls !== 1) throw new Error('unexpected initial parser upgrade: ' + calls);",
    )
    .expect("capture expected initial parser-upgrade failure");
    rt.eval("document.body.removeChild(node);")
        .expect("detach parser-created custom element");
    // Retire the connected-root policy while its legitimate wrapper is still
    // alive, then make the detached component's next policy description dirty.
    rt.apply_opaque_root_policy();
    rt.eval("node.appendChild(document.createElement('span')); node = null; armed = true;")
        .expect("dirty detached candidate group and release wrapper");
    // The first engine collection may only clear targets kept alive by recent
    // WeakRef observations; a second pass ensures the raw cache target is dead.
    rt.engine.force_gc();
    rt.engine.force_gc();
    let _ = rt.collect_garbage();
    rt.eval("console.log(String(calls));")
        .expect("read parser-upgrade constructor count");
    assert_eq!(
        rt.host().borrow().console.last().map(String::as_str),
        Some("1")
    );
}

/// GC bookkeeping is private browser work and must not call mutable author
/// intrinsics while rebuilding a detached component's wrapper ephemeron group.
fn census_gc_policy_uses_captured_intrinsics<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "globalThis.held = document.createElement('div');\
         globalThis.child = document.createElement('span');\
         held.appendChild(child);",
    )
    .expect("create detached component");
    rt.apply_opaque_root_policy();
    rt.eval(
        "globalThis.newChild = document.createElement('em'); held.appendChild(newChild);\
         globalThis.gcSaved = {\
           get: WeakMap.prototype.get, set: WeakMap.prototype.set,\
           del: WeakMap.prototype.delete, split: String.prototype.split,\
           objectSplitSymbol: Object.getOwnPropertyDescriptor(Object.prototype, Symbol.split),\
           stringSplitSymbol: Object.getOwnPropertyDescriptor(String.prototype, Symbol.split),\
           push: Array.prototype.push, define: Object.defineProperty,\
           apply: Reflect.apply\
         };\
         globalThis.poisonCalls = 0;\
         globalThis.poisonGC = function() { poisonCalls++; throw new Error('author intrinsic called'); };\
         Object.defineProperty(Object.prototype, Symbol.split, { configurable: true, get: poisonGC });\
         Object.defineProperty(String.prototype, Symbol.split, { configurable: true, get: poisonGC });\
         WeakMap.prototype.get = poisonGC; WeakMap.prototype.set = poisonGC;\
         WeakMap.prototype.delete = poisonGC; String.prototype.split = poisonGC;\
         Array.prototype.push = poisonGC; Object.defineProperty = poisonGC;\
         Reflect.apply = poisonGC;",
    )
    .expect("poison author-visible intrinsics");
    rt.apply_opaque_root_policy();
    rt.eval(
        "WeakMap.prototype.get = gcSaved.get; WeakMap.prototype.set = gcSaved.set;\
         WeakMap.prototype.delete = gcSaved.del; String.prototype.split = gcSaved.split;\
         Array.prototype.push = gcSaved.push; Object.defineProperty = gcSaved.define;\
         if (gcSaved.objectSplitSymbol) Object.defineProperty(Object.prototype, Symbol.split, gcSaved.objectSplitSymbol);\
         else delete Object.prototype[Symbol.split];\
         if (gcSaved.stringSplitSymbol) Object.defineProperty(String.prototype, Symbol.split, gcSaved.stringSplitSymbol);\
         else delete String.prototype[Symbol.split];\
         Reflect.apply = gcSaved.apply;\
         console.log(String(poisonCalls));",
    )
    .expect("restore poisoned intrinsics");
    assert_eq!(
        rt.host().borrow().console.last().map(String::as_str),
        Some("0")
    );
}

/// GC policy defines own array entries with a trusted descriptor. That
/// descriptor must not inherit a user getter for `get` or hit an inherited
/// numeric setter on Array.prototype.
fn census_gc_policy_uses_inert_array_descriptors<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "globalThis.held = document.createElement('div');\
         held.appendChild(document.createElement('span'));",
    )
    .expect("create detached component");
    rt.apply_opaque_root_policy();
    rt.eval(
        "held.appendChild(document.createElement('em'));\
         globalThis.poisonCalls = 0;\
         globalThis.poisonGC = function() { poisonCalls++; throw new Error('author descriptor called'); };\
         Object.defineProperty(Array.prototype, '0', { configurable: true, get: poisonGC, set: poisonGC });\
         Object.defineProperty(Object.prototype, 'get', { configurable: true, get: poisonGC });",
    )
    .expect("install descriptor and index traps");
    rt.apply_opaque_root_policy();
    rt.eval(
        "delete Object.prototype.get; delete Array.prototype[0];\
         console.log(String(poisonCalls));",
    )
    .expect("remove descriptor and index traps");
    assert_eq!(
        rt.host().borrow().console.last().map(String::as_str),
        Some("0")
    );
}

/// A detached subtree lives as long as script holds *any one* of its wrappers.
/// The sibling and the child here are referenced by nothing but the group, and
/// their identity and state must survive because the parent is held.
fn detached_subtree_keeps_sibling_identity<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "globalThis.held = document.createElement('div');\
         var a = document.createElement('span');\
         var b = document.createElement('span');\
         globalThis.held.appendChild(a);\
         globalThis.held.appendChild(b);\
         a.__mark = 'a'; b.__mark = 'b';\
         a = null; b = null;",
    )
    .expect("setup");
    rt.run_microtasks();
    let _ = rt.collect_garbage();
    let _ = rt.collect_garbage();
    rt.eval(
        "var kids = globalThis.held.childNodes;\
         console.log('marks:' + String(kids[0].__mark) + String(kids[1].__mark));\
         console.log('same:' + String(globalThis.held.firstChild === kids[0]));",
    )
    .expect("read back");
    let host = rt.host();
    let console = &host.borrow().console;
    assert_eq!(
        console[0], "marks:ab",
        "a detached sibling's wrapper was replaced"
    );
    assert_eq!(console[1], "same:true");
}

/// The other direction, which is what keeps the gc-arena soak meaningful: a
/// subtree removed from the document and referenced by nothing is reclaimed at
/// the next tick. Nothing about the policy pins a node script has let go of.
fn removed_unreferenced_subtree_is_reclaimed<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "var d = document.createElement('div');\
         d.setAttribute('id','gone');\
         d.appendChild(document.createElement('span'));\
         d.appendChild(document.createElement('span'));\
         document.appendChild(d);\
         d.setAttribute('touched','1');\
         d = null;",
    )
    .expect("setup");
    rt.run_microtasks();
    let _ = rt.collect_garbage();
    let live_before = rt.host().borrow().dom.live_node_count();
    rt.eval("document.removeChild(document.getElementById('gone'));")
        .expect("remove");
    rt.run_microtasks();
    // Two ticks: the first releases the roots and observes the deaths, the second
    // sweeps the arena once the pins have been retired.
    let _ = rt.collect_garbage();
    let _ = rt.collect_garbage();
    let live_after = rt.host().borrow().dom.live_node_count();
    assert!(
        live_after < live_before,
        "removed unreferenced subtree was not reclaimed: {live_before} -> {live_after} live nodes"
    );
    assert_eq!(
        rt.host().borrow().dom.live_node_count(),
        live_after,
        "collection is not idempotent"
    );
}

/// A detached custom element held by nothing is reclaimed, and a fresh wrapper on
/// re-access is spec-correct because the element itself went with it. One held by
/// script keeps its identity and its constructor-set state, and is never upgraded
/// twice.
fn custom_element_upgrade_is_not_repeated<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "globalThis.ctorCount = 0; globalThis.connectedCount = 0;\
         class Cell extends HTMLElement {\
           constructor(){ super(); globalThis.ctorCount++; this.__state = 'ctor'; }\
           connectedCallback(){ globalThis.connectedCount++; }\
         }\
         customElements.define('x-cell', Cell);\
         var c = document.createElement('x-cell');\
         c.setAttribute('id','c');\
         document.appendChild(c);\
         c = null;",
    )
    .expect("define + connect");
    rt.run_microtasks();
    let _ = rt.collect_garbage();
    let _ = rt.collect_garbage();
    rt.eval(
        "var back = document.getElementById('c');\
         console.log('ctor:' + globalThis.ctorCount + ',connected:' + globalThis.connectedCount + ',state:' + String(back.__state));",
    )
    .expect("re-access");
    assert_eq!(
        rt.host().borrow().console[0],
        "ctor:1,connected:1,state:ctor",
        "a connected custom element was upgraded twice across a collection"
    );

    // Detached and held: identity and state persist.
    rt.eval(
        "globalThis.kept = document.getElementById('c');\
         document.removeChild(globalThis.kept);\
         globalThis.kept.__state = 'held';",
    )
    .expect("detach held");
    let _ = rt.collect_garbage();
    rt.eval(
        "console.log('held:' + String(globalThis.kept.__state) + ',ctor:' + globalThis.ctorCount);",
    )
    .expect("read held");
    assert_eq!(rt.host().borrow().console[1], "held:held,ctor:1");
}

#[test]
fn listener_survives_gc_on_boa() {
    listener_survives_gc::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn listener_survives_gc_on_nova() {
    listener_survives_gc::<script_engine_nova::NovaEngine>();
}

#[test]
fn connected_wrapper_identity_survives_gc_on_boa() {
    connected_wrapper_identity_survives_gc::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn connected_wrapper_identity_survives_gc_on_nova() {
    connected_wrapper_identity_survives_gc::<script_engine_nova::NovaEngine>();
}

#[test]
fn user_weakmap_key_survives_gc_on_boa() {
    user_weakmap_key_survives_gc::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn user_weakmap_key_survives_gc_on_nova() {
    user_weakmap_key_survives_gc::<script_engine_nova::NovaEngine>();
}

#[test]
fn detached_subtree_keeps_sibling_identity_on_boa() {
    detached_subtree_keeps_sibling_identity::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn detached_subtree_keeps_sibling_identity_on_nova() {
    detached_subtree_keeps_sibling_identity::<script_engine_nova::NovaEngine>();
}

#[test]
fn removed_unreferenced_subtree_is_reclaimed_on_boa() {
    removed_unreferenced_subtree_is_reclaimed::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn removed_unreferenced_subtree_is_reclaimed_on_nova() {
    removed_unreferenced_subtree_is_reclaimed::<script_engine_nova::NovaEngine>();
}

#[test]
fn custom_element_upgrade_is_not_repeated_on_boa() {
    custom_element_upgrade_is_not_repeated::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn custom_element_upgrade_is_not_repeated_on_nova() {
    custom_element_upgrade_is_not_repeated::<script_engine_nova::NovaEngine>();
}

/// The gc-arena soak, restated for the opaque-root policy and asserted in **both
/// directions**.
///
/// The old target was "bounded live nodes under churn". The policy changes what
/// the bound is made of, so the target is now **bounded by reachable touched
/// nodes**: a node script has been handed an object for is kept alive while it is
/// reachable, and reclaimed once it is not. Both halves are load-bearing, so both
/// are asserted here — a fix that kept everything would pass a memory bound only
/// by accident of the run length, and a fix that kept nothing would pass an
/// identity check only until the first collection.
///
/// Frame cadence, driven through `Runtime::collect_garbage` — the same call
/// `ScriptedDocument::pump` makes at the end of every frame.
fn gc_soak_bounds_reachable_touched_nodes<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "var container = document.createElement('main');\
         document.appendChild(container);\
         var host = document.createElement('div');\
         host.setAttribute('id','host');\
         container.appendChild(host);\
         var keeper = document.createElement('p');\
         keeper.setAttribute('id','keep');\
         container.appendChild(keeper);\
         keeper.__mark = 'k';\
         keeper.addEventListener('ping', function(){ globalThis.pings++; });\
         keeper = null;\
         globalThis.pings = 0;\
         function churn() {\
           for (var i = 0; i < 50; i++) {\
             var n = document.createElement('span');\
             n.appendChild(document.createTextNode('x'));\
             n.setAttribute('data-i', String(i));\
             host.appendChild(n);\
           }\
           while (host.firstChild) { host.removeChild(host.firstChild); }\
         }",
    )
    .expect("soak setup");

    let mut peak_live = 0usize;
    let mut peak_rooted = 0usize;
    for _ in 0..60 {
        rt.eval("churn()").expect("churn");
        rt.run_microtasks();
        let _ = rt.collect_garbage();
        peak_live = peak_live.max(rt.host().borrow().dom.live_node_count());
        peak_rooted = peak_rooted.max(rt.rooted_reflector_count());
    }

    // Direction one — reclamation. 60 turns x 100 nodes is 6,000 touched nodes;
    // every one of them was connected (so rooted) and then removed (so unrooted
    // and collected). Nothing about wrapper rooting may hold a node script has let
    // go of.
    assert!(
        peak_live < 1000,
        "removed unreferenced subtrees are reclaimed; peak live = {peak_live}"
    );
    assert!(
        peak_rooted < 1000,
        "engine roots track reachable touched nodes; peak rooted = {peak_rooted}"
    );

    // Direction two — identity. The keeper is connected and held by nobody, and it
    // has survived 60 collections with its expando and its listener.
    rt.eval(
        "var k = document.getElementById('keep');\
         k.dispatchEvent(new Event('ping'));\
         console.log('keep:' + String(k.__mark) + ',pings:' + String(globalThis.pings));",
    )
    .expect("keeper read-back");
    assert_eq!(
        rt.host().borrow().console.last().map(String::as_str),
        Some("keep:k,pings:1"),
        "a connected touched node lost its wrapper across the soak"
    );
}

/// What the policy costs per GC tick on a document with thousands of touched
/// nodes, which is the shape it was asked to be cheap on.
///
/// Two regimes are timed because they are the two the policy distinguishes: a
/// tick after a frame that re-parented nothing (the tree-root cache holds, no
/// parent links are walked, nothing crosses either boundary) and a tick after a
/// frame that moved a node (the cache is dropped and every reflector's root is
/// re-derived). The numbers are printed rather than only asserted, because the
/// plan records them; the assertion is a loose ceiling that catches a regression
/// into per-tick quadratic work, not a benchmark gate.
fn opaque_root_policy_cost_is_bounded<E: ScriptEngine>() {
    use std::time::Instant;
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(
        "var host = document.createElement('div');\
         document.appendChild(host);\
         globalThis.touched = 0;\
         for (var i = 0; i < 4000; i++) {\
           var n = document.createElement('span');\
           n.setAttribute('data-i', String(i));\
           host.appendChild(n);\
           globalThis.touched++;\
         }",
    )
    .expect("build");
    rt.run_microtasks();
    // First tick classifies everything; time the steady state after it.
    let _ = rt.collect_garbage();
    let touched = rt.rooted_reflector_count();
    assert!(
        touched >= 4000,
        "expected the built nodes to be touched and rooted, got {touched}"
    );

    // The policy alone, not the collection it precedes: `force_gc` is a full heap
    // mark on both engines and dominates a whole `collect_garbage` call, so timing
    // the tick would say nothing about what this lane added.
    let quiet = Instant::now();
    for _ in 0..20 {
        rt.apply_opaque_root_policy();
    }
    let quiet_us = quiet.elapsed().as_micros() as f64 / 20.0;

    let churny = Instant::now();
    for _ in 0..20 {
        rt.eval("host.appendChild(host.firstChild);")
            .expect("re-parent");
        rt.apply_opaque_root_policy();
    }
    let churny_us = churny.elapsed().as_micros() as f64 / 20.0;

    // The whole tick once, for scale.
    let full = Instant::now();
    let _ = rt.collect_garbage();
    let full_us = full.elapsed().as_micros() as f64;

    eprintln!(
        "[opaque-root cost] {touched} touched nodes: policy on a quiescent frame \
         {quiet_us:.0}us, policy after a re-parent {churny_us:.0}us, one whole \
         collect_garbage {full_us:.0}us"
    );
    assert!(
        quiet_us < 50_000.0 && churny_us < 50_000.0,
        "per-tick policy cost over {touched} touched nodes: quiescent {quiet_us:.0}us, \
         after a re-parent {churny_us:.0}us"
    );
}

#[test]
fn census_p1_create_element_policy_does_not_reenter_constructor_on_boa() {
    census_p1_create_element_policy_does_not_reenter_constructor::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn census_p1_create_element_policy_does_not_reenter_constructor_on_nova() {
    census_p1_create_element_policy_does_not_reenter_constructor::<script_engine_nova::NovaEngine>(
    );
}

#[test]
fn census_p2_customized_builtin_policy_does_not_reenter_constructor_on_boa() {
    census_p2_customized_builtin_policy_does_not_reenter_constructor::<script_engine_boa::BoaEngine>(
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn census_p2_customized_builtin_policy_does_not_reenter_constructor_on_nova() {
    census_p2_customized_builtin_policy_does_not_reenter_constructor::<
        script_engine_nova::NovaEngine,
    >();
}

#[test]
fn census_p3_clone_node_policy_does_not_reenter_constructor_on_boa() {
    census_p3_clone_node_policy_does_not_reenter_constructor::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn census_p3_clone_node_policy_does_not_reenter_constructor_on_nova() {
    census_p3_clone_node_policy_does_not_reenter_constructor::<script_engine_nova::NovaEngine>();
}

#[test]
fn census_p4_parser_upgrade_policy_does_not_reenter_constructor_on_boa() {
    census_p4_parser_upgrade_policy_does_not_reenter_constructor::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn census_p4_parser_upgrade_policy_does_not_reenter_constructor_on_nova() {
    census_p4_parser_upgrade_policy_does_not_reenter_constructor::<script_engine_nova::NovaEngine>(
    );
}

#[test]
fn census_gc_policy_uses_captured_intrinsics_on_boa() {
    census_gc_policy_uses_captured_intrinsics::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn census_gc_policy_uses_captured_intrinsics_on_nova() {
    census_gc_policy_uses_captured_intrinsics::<script_engine_nova::NovaEngine>();
}

#[test]
fn census_gc_policy_uses_inert_array_descriptors_on_boa() {
    census_gc_policy_uses_inert_array_descriptors::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn census_gc_policy_uses_inert_array_descriptors_on_nova() {
    census_gc_policy_uses_inert_array_descriptors::<script_engine_nova::NovaEngine>();
}

#[test]
fn gc_soak_bounds_reachable_touched_nodes_on_boa() {
    gc_soak_bounds_reachable_touched_nodes::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn gc_soak_bounds_reachable_touched_nodes_on_nova() {
    gc_soak_bounds_reachable_touched_nodes::<script_engine_nova::NovaEngine>();
}

#[test]
fn opaque_root_policy_cost_is_bounded_on_boa() {
    opaque_root_policy_cost_is_bounded::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn opaque_root_policy_cost_is_bounded_on_nova() {
    opaque_root_policy_cost_is_bounded::<script_engine_nova::NovaEngine>();
}
