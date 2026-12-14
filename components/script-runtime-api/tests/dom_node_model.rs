// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The DOM node model lane: `DocumentFragment` insertion, `CDATASection` and
//! real `DocumentType` nodes, the `ParentNode` / `ChildNode` mixins,
//! `normalize`, `outerHTML`, namespaced attributes as `Attr` nodes, and
//! `DOMParser` / `XMLSerializer`. Engine-generic bodies instantiated per backend.

use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

fn console<E: ScriptEngine>(source: &str) -> Vec<String> {
    run::<E>(source, false)
}

/// `pump` runs the microtask checkpoint, which is where observer records are
/// delivered.
fn run<E: ScriptEngine>(source: &str, pump: bool) -> Vec<String> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><body></body></html>",
    ));
    rt.eval(source).expect("script");
    if pump {
        rt.run_microtasks();
    }
    let out = rt.host().borrow().console.clone();
    out
}

/// Inserting a fragment moves its children (the DOM's insertion steps), for
/// `appendChild`, `insertBefore` and `replaceChild` alike, and leaves the
/// fragment empty.
fn fragment_insertion_works<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var host = document.createElement('div'); document.body.appendChild(host);\
             var f = document.createDocumentFragment();\
             f.appendChild(document.createElement('a'));\
             f.appendChild(document.createElement('b'));\
             host.appendChild(f);\
             console.log(host.childNodes.length + ',' + f.childNodes.length + ',' + host.innerHTML);\
             var g = document.createDocumentFragment();\
             g.appendChild(document.createElement('i'));\
             host.insertBefore(g, host.firstChild);\
             console.log(host.innerHTML);\
             var h = document.createDocumentFragment();\
             h.appendChild(document.createElement('u'));\
             host.replaceChild(h, host.firstChild);\
             console.log(host.innerHTML);"
        ),
        vec![
            "2,0,<a></a><b></b>",
            "<i></i><a></a><b></b>",
            "<u></u><a></a><b></b>",
        ],
    );
}

/// A fragment insertion is one `childList` record on the fragment (all children
/// removed) and one on the parent (all children added) — the spec's shape.
fn fragment_insertion_records_two_groups_works<E: ScriptEngine>() {
    assert_eq!(
        run::<E>(
            "var host = document.createElement('div'); document.body.appendChild(host);\
             var f = document.createDocumentFragment();\
             f.appendChild(document.createElement('a'));\
             f.appendChild(document.createElement('b'));\
             var seen = [];\
             var o = new MutationObserver(function(records) {\
               for (var i = 0; i < records.length; i++) {\
                 seen.push(records[i].type + ':' + records[i].addedNodes.length + ':' + records[i].removedNodes.length);\
               }\
               console.log(seen.join('|'));\
             });\
             o.observe(host, { childList: true, subtree: true });\
             o.observe(f, { childList: true });\
             host.appendChild(f);",
            true,
        ),
        vec!["childList:0:2|childList:2:0"],
    );
}

/// `document.doctype` names a real `DocumentType`, `createDocumentType` mints
/// one, and `createCDATASection` is XML-only.
fn doctype_and_cdata_works<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var dt = document.doctype;\
             console.log((dt ? dt.nodeType + ',' + dt.name + ',' + (dt instanceof DocumentType) : 'none'));\
             var made = document.implementation.createDocumentType('svg', 'pub', 'sys');\
             console.log(made.nodeType + ',' + made.name + ',' + made.publicId + ',' + made.systemId + ',' + made.nodeName);\
             try { document.createCDATASection('x'); console.log('no-throw'); }\
             catch (e) { console.log(e.name); }\
             var xml = document.implementation.createDocument(null, 'root', null);\
             var c = xml.createCDATASection('a<b');\
             xml.documentElement.appendChild(c);\
             console.log(c.nodeType + ',' + c.data + ',' + (c instanceof Text) + ',' + c.nodeName);\
             console.log(new XMLSerializer().serializeToString(xml));"
        ),
        vec![
            "10,html,true",
            "10,svg,pub,sys,svg",
            "NotSupportedError",
            "4,a<b,true,#cdata-section",
            "<root><![CDATA[a<b]]></root>",
        ],
    );
}

/// The `ParentNode` and `ChildNode` mixins, with the spec's node-or-string
/// conversion.
fn mixins_work<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var host = document.createElement('div'); document.body.appendChild(host);\
             host.append('a', document.createElement('b'), 'c');\
             console.log(host.innerHTML);\
             host.prepend(document.createElement('i'));\
             console.log(host.innerHTML);\
             var b = host.querySelector('b');\
             b.before('X'); b.after('Y');\
             console.log(host.innerHTML);\
             b.replaceWith(document.createElement('u'), 'Z');\
             console.log(host.innerHTML);\
             host.replaceChildren('only');\
             console.log(host.innerHTML + ',' + host.childNodes.length);\
             var t = host.firstChild; t.remove();\
             console.log(host.childNodes.length);"
        ),
        vec![
            "a<b></b>c",
            "<i></i>a<b></b>c",
            "<i></i>aX<b></b>Yc",
            "<i></i>aX<u></u>ZYc",
            "only,1",
            "0",
        ],
    );
}

/// `normalize` merges contiguous text and drops empty text nodes; `outerHTML`
/// reads and replaces the element itself.
fn normalize_and_outer_html_work<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var host = document.createElement('div'); host.id = 'h'; document.body.appendChild(host);\
             host.appendChild(document.createTextNode('a'));\
             host.appendChild(document.createTextNode(''));\
             host.appendChild(document.createTextNode('b'));\
             host.appendChild(document.createElement('i'));\
             host.appendChild(document.createTextNode('c'));\
             console.log(host.childNodes.length);\
             host.normalize();\
             console.log(host.childNodes.length + ',' + host.firstChild.data);\
             console.log(host.outerHTML);\
             host.outerHTML = '<p>1</p><p>2</p>';\
             console.log(document.body.innerHTML);"
        ),
        vec![
            "5",
            "3,ab",
            "<div id=\"h\">ab<i></i>c</div>",
            "<p>1</p><p>2</p>",
        ],
    );
}

/// Attributes carry a real namespace and surface as live `Attr` nodes through
/// `Element.attributes`, `getAttributeNode*` and `setAttributeNode*`.
fn attributes_are_attr_nodes_works<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            "var XLINK = 'http://www.w3.org/1999/xlink';\
             var el = document.createElement('div'); document.body.appendChild(el);\
             el.setAttribute('id', 'one');\
             el.setAttributeNS(XLINK, 'xlink:href', 'u');\
             console.log(el.getAttributeNS(XLINK, 'href') + ',' + el.getAttribute('xlink:href') + ',' + el.hasAttributeNS(XLINK, 'href'));\
             console.log(el.attributes.length + ',' + el.attributes[0].name + ',' + el.attributes[1].name);\
             var a = el.getAttributeNode('id');\
             console.log(a.nodeType + ',' + a.name + ',' + a.value + ',' + (a.ownerElement === el) + ',' + (el.getAttributeNode('id') === a));\
             el.setAttribute('id', 'two');\
             console.log(a.value);\
             a.value = 'three';\
             console.log(el.getAttribute('id'));\
             var ns = el.getAttributeNodeNS(XLINK, 'href');\
             console.log(ns.namespaceURI + ',' + ns.prefix + ',' + ns.localName);\
             var fresh = document.createAttribute('data-x'); fresh.value = 'v';\
             el.setAttributeNode(fresh);\
             console.log(el.getAttribute('data-x') + ',' + el.attributes.length);\
             el.removeAttributeNS(XLINK, 'href');\
             console.log(el.attributes.length + ',' + el.hasAttribute('xlink:href'));\
             console.log(el.getAttributeNames().join('|'));"
        ),
        vec![
            "u,u,true",
            "2,id,xlink:href",
            "2,id,one,true,true",
            "two",
            "three",
            "http://www.w3.org/1999/xlink,xlink,href",
            "v,3",
            "2,false",
            "id|data-x",
        ],
    );
}

fn named_node_map_live_properties<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            const el = document.createElement('div');
            const map = el.attributes;
            el.setAttributeNS('urn:first', 'x', 'first');
            el.setAttributeNS('urn:second', 'x', 'second');
            el.setAttributeNS('urn:case', 'Mixed', 'case');
            el.setAttribute('item', 'reserved');
            const first = el.getAttributeNodeNS('urn:first', 'x');
            const second = el.getAttributeNodeNS('urn:second', 'x');
            console.log(Object.getOwnPropertyNames(map).join(','));
            console.log(Object.keys(map).join(','));
            console.log([map[0] === first, map.x === first, !('Mixed' in map),
                         map.item === NamedNodeMap.prototype.item, map[4] === undefined].join(' '));
            const descriptor = Object.getOwnPropertyDescriptor(map, 'x');
            console.log([descriptor.value === first, descriptor.writable, descriptor.enumerable,
                         descriptor.configurable, Reflect.set(map, '0', second),
                         Reflect.deleteProperty(map, 'x')].join(' '));
            map.note = 'expando';
            el.setAttribute('note', 'attribute');
            el.removeAttributeNS('urn:first', 'x');
            console.log([map[0] === second, map.x === second, first.ownerElement === null,
                         map.note, map.getNamedItem('note').value].join(' '));
            new Document().adoptNode(el);
            console.log(Object.getOwnPropertyNames(map).join(','));
            console.log([el.attributes === map, map.Mixed.value].join(' '));
            "#,
        ),
        vec![
            "0,1,2,3,x",
            "0,1,2,3",
            "true true true true true",
            "true false false true false false",
            "true true true expando attribute",
            "0,1,2,3,x,Mixed,note",
            "true case",
        ],
    );
}

fn set_attribute_updates_the_first_qualified_name<E: ScriptEngine>() {
    assert_eq!(
        run::<E>(
            r#"
            const el = document.createElement('div');
            el.setAttributeNS('urn:first', 'x', 'first');
            el.setAttributeNS('urn:second', 'x', 'second');
            const held = el.getAttributeNodeNS('urn:first', 'x');
            const observer = new MutationObserver(records => {
                console.log(records.length);
                const record = records[0];
                console.log([record.target === el, record.attributeName,
                             record.attributeNamespace, record.oldValue].join(','));
            });
            observer.observe(el, { attributes: true, attributeOldValue: true });
            el.setAttribute('x', 'changed');
            console.log([el.attributes.length, el.getAttribute('x'), held.value,
                         held === el.getAttributeNodeNS('urn:first', 'x'),
                         el.getAttributeNS('urn:second', 'x')].join(','));

            const prefixed = document.createElement('div');
            prefixed.setAttributeNS('urn:first', 'p:x', 'first');
            prefixed.setAttributeNS('urn:second', 'p:x', 'second');
            prefixed.setAttribute('p:x', 'changed');
            console.log([prefixed.attributes.length, prefixed.attributes[0].prefix,
                         prefixed.getAttributeNS('urn:first', 'x'),
                         prefixed.getAttributeNS('urn:second', 'x')].join(','));
            "#,
            true,
        ),
        vec![
            "2,changed,changed,true,second",
            "2,p,changed,second",
            "1",
            "true,x,urn:first,first",
        ],
    );
}

fn reflected_writes_use_the_null_namespace<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            const input = document.createElement('input');
            input.setAttributeNS('urn:other', 'type', 'foreign');
            input.setAttributeNS('urn:other', 'id', 'foreign');
            input.type = 'checkbox';
            input.id = 'local';
            console.log([input.getAttributeNS(null, 'type'),
                         input.getAttributeNS('urn:other', 'type'),
                         input.getAttributeNS(null, 'id'),
                         input.getAttributeNS('urn:other', 'id')].join(','));
            "#,
        ),
        vec!["checkbox,foreign,local,foreign"],
    );
}

fn html_collection_live_keys_and_expandos<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            const root = document.createElement('div');
            const first = root.appendChild(document.createElement('span'));
            first.id = '0';
            first.setAttribute('name', 'shared');
            const foreign = root.appendChild(document.createElementNS('urn:other', 'span'));
            foreign.setAttribute('name', 'ignored');
            foreign.setAttributeNS('urn:attr', 'id', 'foreignId');
            foreign.setAttributeNS(null, 'id', 'shared');
            const collection = root.getElementsByTagName('span');
            const symbol = Symbol();
            Object.defineProperty(collection, 'note', { value: 'kept' });
            collection[symbol] = 'symbol';
            console.log(collection instanceof HTMLCollection);
            console.log(Reflect.ownKeys(collection).filter(key => typeof key === 'string').join(','));
            console.log(Object.keys(collection).join(','));
            console.log([collection.namedItem('shared') === first,
                         collection.namedItem('ignored') === null,
                         collection.namedItem('foreignId') === null].join(' '));
            console.log([Reflect.defineProperty(collection, '5', { value: first }),
                         Reflect.deleteProperty(collection, '0'),
                         Reflect.preventExtensions(collection)].join(' '));
            root.removeChild(first);
            console.log([collection[0] === foreign, collection.shared === foreign,
                         collection.note, collection[symbol]].join(' '));
            "#,
        ),
        vec![
            "true",
            "0,1,shared,note",
            "0,1",
            "true true true",
            "false false false",
            "true true kept symbol",
        ],
    );
}

/// Cloning preserves comments, processing instructions and doctypes, and the
/// static-to-scripted clone carries them into the live document.
fn clone_preserves_every_kind_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(
        "<!doctype html><html><body><!--keep--><div>t</div></body></html>",
    ));
    rt.eval(
        "console.log(document.doctype ? document.doctype.name : 'none');\
         var kinds = [];\
         var kids = document.body.childNodes;\
         for (var i = 0; i < kids.length; i++) kinds.push(kids[i].nodeType);\
         console.log(kinds.join(','));\
         var deep = document.body.cloneNode(true);\
         var out = [];\
         for (var j = 0; j < deep.childNodes.length; j++) out.push(deep.childNodes[j].nodeType);\
         console.log(out.join(','));\
         var pi = document.createProcessingInstruction('t', 'd');\
         console.log(pi.cloneNode(false).nodeType + ',' + pi.cloneNode(false).target);",
    )
    .expect("script");
    assert_eq!(
        rt.host().borrow().console.clone(),
        vec!["html", "8,1", "8,1", "7,t"],
    );
}

/// `DOMParser.parseFromString` builds a fresh document from both parsers, and
/// `baseURI` is the document URL.
fn dom_parser_and_base_uri_work<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));
    rt.set_base_url("https://example.com/a/b.html")
        .expect("base");
    rt.eval(
        "var doc = new DOMParser().parseFromString('<p id=q>hi</p>', 'text/html');\
         console.log(doc.nodeType + ',' + doc.querySelector('p').textContent + ',' + (doc !== document));\
         var xml = new DOMParser().parseFromString('<r><c a=\"1\"/></r>', 'text/xml');\
         console.log(xml.documentElement.nodeName + ',' + xml.documentElement.firstChild.getAttribute('a'));\
         console.log(new XMLSerializer().serializeToString(xml.documentElement));\
         var bad = new DOMParser().parseFromString('', 'text/xml');\
         console.log(bad.documentElement.localName);\
         var unclosed = new DOMParser().parseFromString('<r>', 'application/xml');\
         console.log(unclosed.documentElement.localName + ',' + unclosed.documentElement.namespaceURI);\
         console.log(document.body.baseURI + ',' + document.createAttribute('c').baseURI);",
    )
    .expect("script");
    assert_eq!(
        rt.host().borrow().console.clone(),
        vec![
            "9,hi,true",
            "r,1",
            "<r><c a=\"1\"/></r>",
            "parsererror",
            "parsererror,http://www.mozilla.org/newlayout/xml/parsererror.xml",
            "https://example.com/a/b.html,https://example.com/a/b.html",
        ],
    );
}

fn dom_parser_xml_namespaces<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            var parser = new DOMParser();
            var parse = source => parser.parseFromString(source, 'application/xml').documentElement;
            const describeName = node => node ? [node.nodeName, node.tagName, String(node.prefix),
              node.localName, node.namespaceURI].join('|') : 'missing element';
            console.log(describeName(parse('<xml:x/>')));
            var root = parse('<root xmlns="urn:default" xmlns:p="urn:prefix"><child><p:item><xml:x xml:lang="en"/></p:item></child></root>');
            var child = root.firstElementChild;
            var item = child && child.firstElementChild;
            var xml = item && item.firstElementChild;
            console.log(describeName(child));
            console.log(describeName(item));
            console.log(describeName(xml));
            console.log(xml ? xml.getAttributeNS('http://www.w3.org/XML/1998/namespace', 'lang') : 'missing element');
            for (var source of ['<p:x/>', '<x p:a="1"/>', '<xml:x xmlns:xml="urn:wrong"/>']) {
              var error = parse(source);
              console.log([error.localName, error.namespaceURI].join('|'));
            }
            "#,
        ),
        vec![
            "xml:x|xml:x|xml|x|http://www.w3.org/XML/1998/namespace",
            "child|child|null|child|urn:default",
            "p:item|p:item|p|item|urn:prefix",
            "xml:x|xml:x|xml|x|http://www.w3.org/XML/1998/namespace",
            "en",
            "parsererror|http://www.mozilla.org/newlayout/xml/parsererror.xml",
            "parsererror|http://www.mozilla.org/newlayout/xml/parsererror.xml",
            "parsererror|http://www.mozilla.org/newlayout/xml/parsererror.xml",
        ],
    );
}

fn document_content_type_follows_the_document<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            var parser = new DOMParser(), implementation = document.implementation;
            var types = ['text/xml', 'application/xml', 'application/xhtml+xml', 'image/svg+xml'];
            for (var type of types) {
              var parsed = parser.parseFromString('<root/>', type);
              var broken = parser.parseFromString('<root>', type);
              console.log([parsed.contentType, parsed.cloneNode(true).contentType, broken.contentType].join('|'));
            }
            var html = parser.parseFromString('<p>text', 'text/html');
            var xhtml = implementation.createDocument('http://www.w3.org/1999/xhtml', 'html');
            var svg = implementation.createDocument('http://www.w3.org/2000/svg', 'svg');
            var inert = document.createElement('template').content.ownerDocument;
            console.log([document.contentType, html.contentType, implementation.createHTMLDocument().contentType,
              xhtml.contentType, svg.contentType, implementation.createDocument(null, 'root').contentType,
              new Document().contentType, inert.contentType, inert.cloneNode().contentType].join('|'));
            var descriptor = Object.getOwnPropertyDescriptor(Document.prototype, 'contentType');
            console.log([descriptor.enumerable, descriptor.configurable, descriptor.get.name,
              descriptor.set === undefined, Object.hasOwn(document, 'contentType')].join('|'));
            try { descriptor.get.call(document.body); } catch (error) { console.log(error.name); }
            "#,
        ),
        vec![
            "text/xml|text/xml|text/xml",
            "application/xml|application/xml|application/xml",
            "application/xhtml+xml|application/xhtml+xml|application/xhtml+xml",
            "image/svg+xml|image/svg+xml|image/svg+xml",
            "text/html|text/html|text/html|application/xhtml+xml|image/svg+xml|application/xml|application/xml|application/xml|application/xml",
            "true|true|get contentType|true|false",
            "TypeError",
        ],
    );
}

/// `compatMode` reads each document's own mode: the parse's for a loaded page
/// and a `DOMParser` result, no-quirks for a document no parser decided.
fn compat_mode_follows_the_document_works<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<html><body></body></html>"));
    rt.eval(
        "console.log(document.compatMode);\
         var mode = function(s) {\
           return new DOMParser().parseFromString(s, 'text/html').compatMode;\
         };\
         console.log(mode('<p>x') + ',' + mode('<!DOCTYPE html><p>x'));\
         console.log(document.implementation.createHTMLDocument('t').compatMode);",
    )
    .expect("script");
    assert_eq!(
        rt.host().borrow().console.clone(),
        vec!["BackCompat", "BackCompat,CSS1Compat", "CSS1Compat"],
    );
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
    fragment_insertion_works,
    fragment_insertion_on_boa,
    fragment_insertion_on_nova
);
per_backend!(
    fragment_insertion_records_two_groups_works,
    fragment_records_on_boa,
    fragment_records_on_nova
);
per_backend!(
    doctype_and_cdata_works,
    doctype_and_cdata_on_boa,
    doctype_and_cdata_on_nova
);
per_backend!(mixins_work, mixins_on_boa, mixins_on_nova);
per_backend!(
    normalize_and_outer_html_work,
    normalize_outer_html_on_boa,
    normalize_outer_html_on_nova
);
per_backend!(
    attributes_are_attr_nodes_works,
    attributes_on_boa,
    attributes_on_nova
);
per_backend!(
    set_attribute_updates_the_first_qualified_name,
    set_attribute_qualified_name_on_boa,
    set_attribute_qualified_name_on_nova
);
per_backend!(
    reflected_writes_use_the_null_namespace,
    reflected_writes_null_namespace_on_boa,
    reflected_writes_null_namespace_on_nova
);
per_backend!(
    html_collection_live_keys_and_expandos,
    html_collection_live_keys_on_boa,
    html_collection_live_keys_on_nova
);
per_backend!(
    named_node_map_live_properties,
    named_node_map_live_properties_on_boa,
    named_node_map_live_properties_on_nova
);
per_backend!(
    clone_preserves_every_kind_works,
    clone_kinds_on_boa,
    clone_kinds_on_nova
);
per_backend!(
    dom_parser_and_base_uri_work,
    dom_parser_on_boa,
    dom_parser_on_nova
);
per_backend!(
    dom_parser_xml_namespaces,
    dom_parser_xml_namespaces_on_boa,
    dom_parser_xml_namespaces_on_nova
);
per_backend!(
    document_content_type_follows_the_document,
    document_content_type_on_boa,
    document_content_type_on_nova
);
per_backend!(
    compat_mode_follows_the_document_works,
    compat_mode_on_boa,
    compat_mode_on_nova
);

#[path = "dom_node_model/markup.rs"]
mod markup;
#[path = "dom_node_model/node_list.rs"]
mod node_list;
