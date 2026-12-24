use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, Runtime};

use super::{console, run};

fn outer_html_uses_markup_context<E: ScriptEngine>() {
    assert_eq!(
        run::<E>(
            r#"
            var tr = document.createElement('tr');
            var old = tr.appendChild(document.createElement('td'));
            var observer = new MutationObserver(function(records) {
              for (var record of records) {
                console.log([record.type, record.addedNodes.length, record.removedNodes.length,
                  record.removedNodes[0] === old].join('|'));
              }
            });
            observer.observe(tr, { childList: true });
            old.outerHTML = '<td>A</td><th>B</th>';
            console.log(tr.innerHTML);

            var svgNs = 'http://www.w3.org/2000/svg';
            var svg = document.createElementNS(svgNs, 'g');
            svg.appendChild(document.createElementNS(svgNs, 'circle')).outerHTML =
              '<linearGradient/><foreignObject><p>HTML</p></foreignObject>';
            console.log([svg.firstChild.localName, svg.firstChild.namespaceURI,
              svg.lastChild.firstChild.namespaceURI].join('|'));
            var math = document.createElementNS('http://www.w3.org/1998/Math/MathML', 'annotation-xml');
            math.setAttribute('encoding', 'text/html');
            math.appendChild(document.createElement('span')).outerHTML = '<aside>integration point</aside>';
            console.log(math.firstChild.localName + '|' + math.firstChild.namespaceURI);
            var form = document.createElement('form');
            var section = form.appendChild(document.createElement('section'));
            section.appendChild(document.createElement('p')).outerHTML = '<form><input></form>';
            console.log(section.firstChild.localName + '|' + (section.firstChild.form === form));

            var host = document.createElement('div');
            document.body.appendChild(host);
            host.appendChild(document.createElement('p')).outerHTML =
              '<script>console.log("unexpected script")</script><p>end</p>';
            console.log(host.firstChild.localName + '|' + host.lastChild.textContent);

            var fragment = document.createDocumentFragment();
            fragment.appendChild(document.createElement('p')).outerHTML = '<tr><td>body context</td></tr>';
            console.log(fragment.firstChild.data);
            var detached = document.createElement('p');
            detached.outerHTML = '<b>unused</b>';
            host.lastChild.outerHTML = null;
            console.log([detached.parentNode === null, detached.localName, host.childNodes.length].join('|'));

            var xml = new DOMParser().parseFromString(
              '<root xmlns="urn:default" xmlns:p="urn:prefix"><parent><old/></parent></root>', 'text/xml');
            var parent = xml.documentElement.firstChild;
            parent.firstChild.outerHTML = '<p:Child p:attr="v"/><Local/>';
            console.log([parent.firstChild.nodeName, parent.firstChild.namespaceURI,
              parent.firstChild.getAttributeNS('urn:prefix', 'attr'), parent.lastChild.nodeName,
              parent.lastChild.namespaceURI, parent.lastChild.ownerDocument === xml].join('|'));
            var retained = parent.lastChild;
            try { retained.outerHTML = '<p:unclosed>'; }
            catch (error) { console.log(error.name + '|' + (parent.lastChild === retained)); }
            parent.setAttributeNS('http://www.w3.org/2000/xmlns/', 'xmlns:p', 'urn:shadow');
            retained.outerHTML = '<p:Child/>';
            console.log(parent.lastChild.nodeName + '|' + parent.lastChild.namespaceURI);
            "#,
            true,
        ),
        vec![
            "<td>A</td><th>B</th>",
            "linearGradient|http://www.w3.org/2000/svg|http://www.w3.org/1999/xhtml",
            "aside|http://www.w3.org/1999/xhtml",
            "input|true",
            "script|end",
            "body context",
            "true|p|1",
            "p:Child|urn:prefix|v|Local|urn:default|true",
            "SyntaxError|true",
            "p:Child|urn:shadow",
            "childList|2|1|true",
        ],
    );
}

fn xml_serializer_preserves_namespace_bindings<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            var parser = new DOMParser();
            var serializer = new XMLSerializer();
            console.log(Object.prototype.toString.call(parser));
            console.log(Object.prototype.toString.call(serializer));
            for (var ctor of [DOMParser, XMLSerializer]) {
              var tag = Object.getOwnPropertyDescriptor(ctor.prototype, Symbol.toStringTag);
              console.log([tag.configurable, tag.enumerable, tag.writable].join('|'));
            }
            var doc = new Document();
            var xmlns = 'http://www.w3.org/2000/xmlns/';
            var root = doc.createElement('root');
            root.setAttributeNS(xmlns, 'xmlns:p', 'urn:first');
            root.setAttributeNS(xmlns, 'xmlns:q', 'urn:first');
            root.setAttributeNS(xmlns, 'xmlns:ns2', 'urn:occupied');
            var child = root.appendChild(doc.createElementNS('urn:default', 'Child'));
            child.setAttributeNS('urn:first', 'kept', 'one');
            child.setAttributeNS('urn:generated', 'p:new', 'two\tthree');
            child.setAttributeNS(xmlns, 'xmlns:p', 'urn:shadow');
            child.setAttributeNS(xmlns, 'xmlns:ns1', 'urn:local');
            child.appendChild(doc.createElement('reset'));
            root.appendChild(doc.createElement('sibling')).setAttributeNS('urn:sibling', 'value', 'four');
            var markup = serializer.serializeToString(root);
            console.log(markup);
            var reparsed = parser.parseFromString(markup, 'text/xml').documentElement;
            var result = reparsed.firstChild;
            console.log([result.namespaceURI, result.firstChild.namespaceURI,
              result.getAttributeNS('urn:first', 'kept'), result.getAttributeNS('urn:generated', 'new'),
              reparsed.lastChild.getAttributeNS('urn:sibling', 'value')].join('|'));
            var kept = result.getAttributeNodeNS('urn:first', 'kept');
            var generated = result.getAttributeNodeNS('urn:generated', 'new');
            var sibling = reparsed.lastChild.getAttributeNodeNS('urn:sibling', 'value');
            console.log([result.nodeName, result.firstChild.nodeName, kept.name, generated.name,
              sibling.name].join('|'));
            var conflict = doc.createElementNS('urn:element', 'p:element');
            conflict.setAttributeNS(xmlns, 'xmlns:p', 'urn:other');
            console.log(serializer.serializeToString(conflict));
            var template = document.createElement('template');
            template.content.appendChild(document.createElement('br'));
            console.log(serializer.serializeToString(template));
            console.log(serializer.serializeToString(doc.implementation.createDocumentType('root', 'pub', 'a"b')));
            console.log(serializer.serializeToString(doc.createAttribute('attr')) === '');
            try { serializer.serializeToString({ nodeType: 3, data: 'fake' }); }
            catch (error) { console.log(error.name); }
            "#,
        ),
        vec![
            "[object DOMParser]",
            "[object XMLSerializer]",
            "true|false|false",
            "true|false|false",
            concat!(
                r#"<root xmlns:p="urn:first" xmlns:q="urn:first" xmlns:ns2="urn:occupied">"#,
                r#"<Child xmlns="urn:default" q:kept="one" xmlns:ns3="urn:generated" ns3:new="two&#9;three" xmlns:p="urn:shadow" xmlns:ns1="urn:local">"#,
                r#"<reset xmlns=""/></Child><sibling xmlns:ns4="urn:sibling" ns4:value="four"/></root>"#,
            ),
            "urn:default||one|two\tthree|four",
            "Child|reset|q:kept|ns3:new|ns4:value",
            r#"<ns1:element xmlns:ns1="urn:element" xmlns:p="urn:other"/>"#,
            r#"<template xmlns="http://www.w3.org/1999/xhtml"><br /></template>"#,
            r#"<!DOCTYPE root PUBLIC "pub" "a"b">"#,
            "true",
            "TypeError",
        ],
    );
}

const XHTML_SERIALIZATION_WPT: &str =
    include_str!("../../../../tests/fixtures/wpt/tests/domparsing/xml-serialization.xhtml");

struct XhtmlSerializationResponse;

impl FetchHandler for XhtmlSerializationResponse {
    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        assert_eq!(request.url, "https://example.test/xhr/serialization.xhtml");
        FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".to_owned(),
            response_type: "basic".to_owned(),
            url: "https://example.test/final/xml-serialization.xhtml".to_owned(),
            redirected: true,
            headers: vec![("content-type".into(), "application/xhtml+xml".into())],
            body: XHTML_SERIALIZATION_WPT.as_bytes().to_vec(),
        }
    }
}

fn xhtml_xml_serialization_fixture<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("runtime");
    runtime.load_dom(&StaticDocument::parse("<!DOCTYPE html><html></html>"));
    runtime
        .set_base_url("https://example.test/xhr/host.html")
        .expect("host URL");
    runtime.set_fetch_handler(Box::new(XhtmlSerializationResponse));
    let script = runtime
        .eval(
            r#"
        var xhr = new XMLHttpRequest();
        xhr.open('GET', 'serialization.xhtml', false);
        xhr.send();
        var xhtml = xhr.responseXML;
        var script = xhtml.getElementsByTagNameNS('http://www.w3.org/1999/xhtml', 'script').item(2);
        script.textContent;
        "#,
        )
        .expect("XHTML inline CDATA");
    let script = runtime.value_to_string(&script).expect("script source");
    let (_, cdata) = XHTML_SERIALIZATION_WPT
        .split_once("<![CDATA[")
        .expect("CDATA open");
    let (source, _) = cdata.split_once("]]>").expect("CDATA close");
    assert_eq!(script, source.replace("\r\n", "\n"));

    let results = runtime
        .run_testharness(
            include_str!("../../../../tests/fixtures/wpt/tests/resources/testharness.js"),
            r#"
        test(function() {
          assert_equals(window.document.contentType, 'text/html');
          assert_equals(xhtml.contentType, 'application/xhtml+xml');
          assert_equals(xhtml.URL, 'https://example.test/final/xml-serialization.xhtml');
          assert_equals(xhtml.baseURI, xhtml.URL);
          assert_equals(script.baseURI, xhtml.baseURI);
          assert_equals(script.ownerDocument, xhtml);
          assert_equals(xhtml.createElement('DiV').tagName, 'DiV');
        }, 'XHTML mode, redirected base and script ownership');
        new Function('document', script.textContent)(xhtml);
        "#,
        )
        .expect("XHTML fixture assertions");
    assert_eq!(
        runtime.harness_completion().map(|value| value.status),
        Some(0)
    );
    let authored_tests = source
        .lines()
        .filter(|line| line.trim_start().starts_with("test("))
        .count();
    assert_eq!(results.len(), authored_tests + 1, "{results:#?}");
    let failures: Vec<_> = results.iter().filter(|result| !result.passed()).collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

fn markup_properties_follow_the_document_syntax<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            var ns = 'http://www.w3.org/1999/xhtml';
            var xml = document.implementation.createDocument(ns, 'html', null);
            var attempt = function(action) {
              try { return action(); } catch (error) { return error.name; }
            };
            var box = xml.documentElement.appendChild(xml.createElementNS(ns, 'div'));
            box.innerHTML = 'a&amp;<br/><p:x xmlns:p="urn:p"/><![CDATA[<c>]]>';
            console.log(box.innerHTML);
            console.log(box.outerHTML);
            console.log(attempt(() => { box.innerHTML = '<br>'; return 'parsed'; }) + '|' + box.childNodes.length);
            for (var node of [xml.createTextNode('\f'), xml.createComment('a--b'),
                xml.createProcessingInstruction('XML', ''), xml.createElementNS(ns, 'ok')]) {
              box.replaceChildren(node);
              console.log(attempt(() => box.innerHTML));
            }
            box.setAttribute('a', '\u0001');
            console.log(attempt(() => box.outerHTML) + '|' + new XMLSerializer().serializeToString(box).length);
            var html = document.createElement('div');
            html.innerHTML = '<br><i>x';
            console.log(html.innerHTML + '|' + html.outerHTML);
            var template = xml.createElementNS(ns, 'template');
            template.innerHTML = '<br/>';
            console.log(template.innerHTML + '|' + template.content.ownerDocument.contentType);
            "#,
        ),
        vec![
            r#"a&amp;<br xmlns="http://www.w3.org/1999/xhtml" /><p:x xmlns:p="urn:p"/><![CDATA[<c>]]>"#,
            concat!(
                r#"<div xmlns="http://www.w3.org/1999/xhtml">a&amp;<br />"#,
                r#"<p:x xmlns:p="urn:p"/><![CDATA[<c>]]></div>"#,
            ),
            "SyntaxError|4",
            "InvalidStateError",
            "InvalidStateError",
            "InvalidStateError",
            r#"<ok xmlns="http://www.w3.org/1999/xhtml"></ok>"#,
            "InvalidStateError|63",
            "<br><i>x</i>|<div><br><i>x</i></div>",
            r#"<br xmlns="http://www.w3.org/1999/xhtml" />|application/xml"#,
        ],
    );
}

fn adjacent_insertion_takes_four_positions<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            var attempt = function(action) {
              try { return action(); } catch (error) { return error.name; }
            };
            document.body.innerHTML = '<p id=p>-</p>';
            var p = document.getElementById('p');
            var ran = 0;
            p.insertAdjacentHTML('beforeBegin', '<i></i>');
            p.insertAdjacentHTML('AFTERBEGIN', '<b></b><script>ran++;<\/script>');
            p.insertAdjacentText('beforeend', '<u>');
            console.log(p.insertAdjacentElement('afterend', document.createElement('s')).localName);
            console.log(document.body.innerHTML + '|' + ran);
            var loose = document.createElement('div');
            console.log(attempt(() => loose.insertAdjacentElement('afterend', p)) + '|' + (p.parentNode === document.body));
            console.log(attempt(() => loose.insertAdjacentHTML('afterend', '')));
            console.log(attempt(() => document.documentElement.insertAdjacentHTML('beforebegin', '')));
            console.log(attempt(() => p.insertAdjacentHTML('beforebeg\u0130n', '')));
            console.log(attempt(() => p.insertAdjacentElement('beforeend', document.createTextNode(''))));
            console.log(attempt(() => p.insertAdjacentHTML('beforeend')));
            console.log([
              () => p.insertAdjacentHTML(Symbol(), ''), () => p.insertAdjacentHTML('beforeend', Symbol()),
              () => p.insertAdjacentText(Symbol(), ''), () => p.insertAdjacentText('beforeend', Symbol()),
              () => p.insertAdjacentElement(Symbol(), p)
            ].map(attempt).join());
            var insertBefore = Node.prototype.insertBefore, calls = 0;
            Node.prototype.insertBefore = function() { calls++; };
            var target = document.createElement('p');
            target.insertAdjacentHTML('beforeend', '<i></i>');
            target.insertAdjacentText('beforeend', 'text');
            target.insertAdjacentElement('beforeend', document.createElement('b'));
            Node.prototype.insertBefore = insertBefore;
            console.log(target.innerHTML + calls);
            document.documentElement.insertAdjacentHTML('beforeend', '<td>cell</td>');
            console.log(document.documentElement.lastChild.nodeName);
            var row = document.createElement('tr');
            row.insertAdjacentHTML('beforeend', '<td>cell</td>');
            console.log(row.innerHTML);
            "#,
        ),
        vec![
            "s",
            "<i></i><p id=\"p\"><b></b><script>ran++;</script>-&lt;u&gt;</p><s></s>|0",
            "null|true",
            "NoModificationAllowedError",
            "NoModificationAllowedError",
            "SyntaxError",
            "TypeError",
            "TypeError",
            "TypeError,TypeError,TypeError,TypeError,TypeError",
            "<i></i>text<b></b>0",
            "#text",
            "<td>cell</td>",
        ],
    );
}

fn contextual_fragments_hold_runnable_scripts<E: ScriptEngine>() {
    assert_eq!(
        console::<E>(
            r#"
            var ran = 0;
            var fragmentIn = function(node, markup) {
              var range = (node.ownerDocument || node).createRange();
              range.setStart(node, 0);
              return range.createContextualFragment(markup);
            };
            var fragment = fragmentIn(document.body, '<script>ran++;<\/script>');
            console.log(ran);
            document.body.appendChild(fragment);
            console.log(ran);
            var open = fragmentIn(document.body, '<script>ran++;').firstChild;
            document.body.appendChild(open);
            open.appendChild(document.createTextNode('ran++;'));
            document.body.appendChild(open.cloneNode(true));
            console.log(open.isConnected + '|' + ran);
            console.log(fragmentIn(document, '<td>x</td>').firstChild.nodeName);
            var ns = 'http://www.w3.org/1999/xhtml';
            var xml = document.implementation.createDocument(ns, 'html', null);
            var page = '<html xmlns="' + ns + '"><head><title>t</title></head><body><p/></body></html>';
            var names = node => Array.from(node.childNodes, child => child.localName).join();
            console.log(names(fragmentIn(xml.documentElement, page)));
            console.log(names(fragmentIn(xml.documentElement, '<html xmlns="urn:x"><head/></html>')));
            console.log(fragmentIn(xml.documentElement, page).ownerDocument === xml);
            "#,
        ),
        vec!["0", "1", "true|1", "#text", "title,p", "html", "true"],
    );
}

per_backend!(
    outer_html_uses_markup_context,
    outer_html_markup_context_on_boa,
    outer_html_markup_context_on_nova
);
per_backend!(
    xml_serializer_preserves_namespace_bindings,
    xml_serializer_namespace_bindings_on_boa,
    xml_serializer_namespace_bindings_on_nova
);
per_backend!(
    markup_properties_follow_the_document_syntax,
    markup_properties_follow_the_document_syntax_on_boa,
    markup_properties_follow_the_document_syntax_on_nova
);
per_backend!(
    adjacent_insertion_takes_four_positions,
    adjacent_insertion_takes_four_positions_on_boa,
    adjacent_insertion_takes_four_positions_on_nova
);
per_backend!(
    contextual_fragments_hold_runnable_scripts,
    contextual_fragments_hold_runnable_scripts_on_boa,
    contextual_fragments_hold_runnable_scripts_on_nova
);
per_backend!(
    xhtml_xml_serialization_fixture,
    xhtml_xml_serialization_fixture_on_boa,
    xhtml_xml_serialization_fixture_on_nova
);
