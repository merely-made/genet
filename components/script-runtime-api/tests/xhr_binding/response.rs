// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::read;
use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    CookieProvider, FetchHandler, FetchOutcome, FetchRequest, Runtime, SharedClock,
};

pub(super) struct EncodedResponse {
    pub(super) content_type: Option<&'static str>,
    pub(super) bytes: &'static [u8],
}

impl FetchHandler for EncodedResponse {
    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".to_owned(),
            response_type: "basic".to_owned(),
            url: request.url,
            redirected: false,
            headers: self
                .content_type
                .into_iter()
                .map(|value| ("content-type".to_owned(), value.to_owned()))
                .collect(),
            body: self.bytes.to_vec(),
        }
    }
}

fn xml_response<E: ScriptEngine>(bytes: &'static [u8]) -> Runtime<E> {
    document_response("application/xml", bytes)
}

fn document_response<E: ScriptEngine>(
    content_type: &'static str,
    bytes: &'static [u8],
) -> Runtime<E> {
    send_response(Some(content_type), bytes, "x.responseType = 'document';")
}

fn send_response<E: ScriptEngine>(
    content_type: Option<&'static str>,
    bytes: &'static [u8],
    options: &str,
) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.load_dom(&StaticDocument::parse("<!doctype html><html></html>"));
    rt.set_fetch_handler(Box::new(EncodedResponse {
        content_type,
        bytes,
    }));
    rt.eval(&format!(
        "var x = new XMLHttpRequest(); x.open('GET', 'http://x/first'); {options} x.send();",
    ))
    .unwrap();
    rt.run_microtasks();
    rt
}

pub(super) fn response_document_collections<E: ScriptEngine>() {
    let mut rt = xml_response::<E>(
        br#"<r xmlns:h="http://www.w3.org/1999/xhtml"><img/><h:img id="pic"/><h:form/>
            <h:a/><h:area href=""/><a href="ignored"/></r>"#,
    );
    assert_eq!(
        read(&mut rt, "var doc = x.responseXML, links = doc.links, images = doc.images;
            [images instanceof HTMLCollection, images.length, images.namedItem('pic').id,
             doc.forms.length, links.length, links[0].localName,
             doc.styleSheets !== document.styleSheets, doc.styleSheets === doc.styleSheets].join('|')"),
        "true|1|pic|1|1|area|true|true",
    );
    assert_eq!(
        read(&mut rt, "var a = doc.getElementsByTagNameNS('http://www.w3.org/1999/xhtml', 'a')[0];
            a.setAttribute('href', ''); document.body.appendChild(images[0]);
            [links === doc.links, links.length, links[0] === a, images.length, document.images.length].join('|')"),
        "true|2|true|0|1",
    );
}

pub(super) fn response_document_content_type<E: ScriptEngine>() {
    let mut rt = document_response::<E>("application/example+xml; charset=UTF-8", b"<root/>");
    assert_eq!(
        read(
            &mut rt,
            "[x.responseXML.contentType, x.response.cloneNode().contentType].join('|')",
        ),
        "application/example+xml|application/example+xml",
    );
    let mut rt = document_response::<E>("application/xhtml+xml", b"<root/>");
    assert_eq!(
        read(
            &mut rt,
            "var doc = x.responseXML; var element = doc.createElement('MixedCase');
             [doc.contentType, element.namespaceURI, element.localName, element.tagName].join('|')",
        ),
        "application/xhtml+xml|http://www.w3.org/1999/xhtml|MixedCase|MixedCase",
    );
}

pub(super) fn response_document_media_type<E: ScriptEngine>() {
    let cases = [
        (Some("text/html"), "", "null"),
        (
            Some("text/html"),
            "x.responseType = 'document';",
            "text/html:html",
        ),
        (None, "", "text/xml:root"),
        (Some("bogus+xml"), "", "text/xml:root"),
        (Some("*/*"), "", "text/xml:root"),
        (Some("text/plain, bogus, */*"), "", "null"),
        (
            Some("text/plain"),
            "x.overrideMimeType('image/svg+xml');",
            "image/svg+xml:root",
        ),
        (
            Some("text/xml"),
            "x.overrideMimeType('text/plain');",
            "null",
        ),
        (Some(r#"text/xml; title="one,two", text/plain"#), "", "null"),
        (
            Some(r#"text/xml; title="one, text/plain; test=value""#),
            "",
            "text/xml:root",
        ),
    ];
    for (content_type, options, expected) in cases {
        let mut rt = send_response::<E>(content_type, b"<root/>", options);
        assert_eq!(
            read(
                &mut rt,
                "var doc = x.responseXML;
                 [x.readyState, x.status, doc === null ? 'null' :
                  doc.contentType + ':' + doc.documentElement.localName].join('|')",
            ),
            format!("4|200|{expected}"),
            "Content-Type {content_type:?}, options {options:?}",
        );
    }
}

pub(super) fn malformed_xml_response<E: ScriptEngine>() {
    let mut rt = xml_response::<E>(b"<unclosed>");
    assert_eq!(
        read(
            &mut rt,
            "[x.readyState, x.status, x.responseXML === null, x.response === null].join('|')",
        ),
        "4|200|true|true",
    );
}

pub(super) fn authored_parsererror_response<E: ScriptEngine>() {
    let cases: [(&[u8], &str); 2] = [
        (
            br#"<parsererror xmlns="http://www.mozilla.org/newlayout/xml/parsererror.xml">&#65;&amp;</parsererror>"#,
            "http://www.mozilla.org/newlayout/xml/parsererror.xml",
        ),
        (b"<parsererror>&#65;&amp;</parsererror>", "null"),
    ];
    for (bytes, namespace) in cases {
        let mut rt = xml_response::<E>(bytes);
        assert_eq!(
            read(
                &mut rt,
                "var doc = x.response; var root = doc && doc.documentElement;
                 [doc instanceof Document, x.responseXML === doc, x.response === doc,
                  root && root.localName, String(root && root.namespaceURI),
                  root && root.textContent].join('|')",
            ),
            format!("true|true|true|parsererror|{namespace}|A&"),
            "authored parsererror with namespace {namespace}",
        );
    }
}

pub(super) fn response_document_after_reopen<E: ScriptEngine>() {
    let mut rt = xml_response::<E>(b"<root/>");
    assert_eq!(
        read(
            &mut rt,
            "var first = x.responseXML; first instanceof Document &&
             first.documentElement.localName === 'root' && x.response === first",
        ),
        "true",
    );
    rt.eval(
        "x.open('GET', 'http://x/second');
         Object.defineProperty(x, 'responseXML', { configurable: true, get: function() {
             throw new Error('shadowed responseXML');
         }});
         x.send();",
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(
        read(
            &mut rt,
            "var second = x.response; delete x.responseXML;
             second instanceof Document && second.documentElement.localName === 'root' &&
             second !== first && x.responseXML === second",
        ),
        "true",
    );
}

fn assert_response_charset<E: ScriptEngine>(
    content_type: &'static str,
    bytes: &'static [u8],
    override_mime: Option<&str>,
    expected: &str,
) {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_fetch_handler(Box::new(EncodedResponse {
        content_type: Some(content_type),
        bytes,
    }));
    rt.eval(
        "var x = new XMLHttpRequest(); x.open('GET', 'http://x/encoded'); x.responseType = 'text';",
    )
    .unwrap();
    if let Some(mime) = override_mime {
        rt.eval(&format!("x.overrideMimeType({mime:?});")).unwrap();
    }
    rt.eval("x.send();").unwrap();
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "[x.status, x.responseText, x.response].join('|')"),
        format!("200|{expected}|{expected}"),
        "Content-Type {content_type}, override {override_mime:?}",
    );
}

pub(super) fn shift_jis_response_charset<E: ScriptEngine>() {
    let bytes = b"\x83e\x83X\x83g";
    assert_response_charset::<E>("text/plain;charset=Shift_JIS", bytes, None, "テスト");
    assert_response_charset::<E>(
        "text/plain;charset=Shift_JIS, text/plain",
        bytes,
        None,
        "テスト",
    );
    assert_response_charset::<E>(
        "text/plain;charset=UTF-8",
        bytes,
        Some("text/plain;charset=Shift-JIS"),
        "テスト",
    );
}

pub(super) fn windows_1252_response_charset<E: ScriptEngine>() {
    assert_response_charset::<E>(
        "text/plain;charset=windows-1252",
        b"\x80\x93\x94",
        None,
        "€“”",
    );
    assert_response_charset::<E>(
        "text/plain;charset=Shift_JIS",
        b"\x80",
        Some("text/plain;charset=windows-1252"),
        "€",
    );
    assert_response_charset::<E>(
        "text/plain;charset=iso-8859-1",
        b"\x80",
        Some("text/plain"),
        "€",
    );
    for (mime, expected) in [
        ("text/plain;charset=", "€"),
        (r#"text/plain;charset="""#, "�"),
        (
            r#"text/plain;title=";charset=UTF-8";charset=windows-1252"#,
            "€",
        ),
    ] {
        assert_response_charset::<E>(
            "text/plain;charset=windows-1252",
            b"\x80",
            Some(mime),
            expected,
        );
    }
}

pub(super) fn response_charset_fallback_and_bom<E: ScriptEngine>() {
    assert_response_charset::<E>("text/plain;charset=unrecognized", b"\xC3\xA9", None, "é");
    assert_response_charset::<E>(
        "text/plain;charset=windows-1252",
        b"\xEF\xBB\xBF\xC3\xA9",
        None,
        "é",
    );
    assert_response_charset::<E>("text/plain;charset=Shift_JIS", b"\xFF\xFEA\0", None, "A");
}

struct DocumentMetadataResponse;

impl FetchHandler for DocumentMetadataResponse {
    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        let mut headers = vec![("content-type".to_owned(), "application/xml".to_owned())];
        let modified = match request.url.rsplit('/').next() {
            Some("dated") => Some("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some("epoch") => Some("Thu, 01 Jan 1970 00:00:00 GMT"),
            Some("before-epoch") => Some("Wed, 31 Dec 1969 23:59:59 GMT"),
            Some("leap-day") => Some("Thu Feb 29 12:34:56 1968"),
            Some("wrong-weekday") => Some("Fri, 29 Feb 1968 12:34:56 GMT"),
            Some("invalid") => Some("invalid"),
            _ => None,
        };
        if let Some(value) = modified {
            headers.push(("last-modified".to_owned(), value.to_owned()));
        }
        FetchOutcome {
            network_error: false,
            status: 200,
            status_text: "OK".to_owned(),
            response_type: "cors".to_owned(),
            url: "https://final.test:8443/result.xml#part".to_owned(),
            redirected: true,
            headers,
            body: b"<root><title>Unrelated title</title></root>".to_vec(),
        }
    }
}

struct LiveCookies;

impl CookieProvider for LiveCookies {
    fn get_cookies(&self) -> String {
        "active=1".to_owned()
    }

    fn set_cookie(&self, _: &str) {
        panic!("a response document may not write to the active cookie store");
    }
}

pub(super) fn detached_response_document_metadata<E: ScriptEngine>() {
    let receipt_time = 1_700_000_000_000.0;
    let clock = SharedClock::from_reader(receipt_time, || 0.0);
    let mut rt = Runtime::<E>::with_clock(clock.clone()).unwrap();
    rt.set_base_url("https://requester.test:8443/page").unwrap();
    rt.set_fetch_handler(Box::new(DocumentMetadataResponse));
    rt.set_cookie_provider(Box::new(LiveCookies));
    rt.eval(
        r#"function request(path, async) {
             var xhr = new XMLHttpRequest(); xhr.open('GET', path, async); xhr.send(); return xhr;
           }
           var dated = request('/dated', false), fallback = request('/fallback', true),
               invalid = request('/invalid', true), epoch = request('/epoch', false),
               beforeEpoch = request('/before-epoch', false), leapDay = request('/leap-day', true),
               wrongWeekday = request('/wrong-weekday', true);"#,
    )
    .unwrap();
    rt.run_microtasks();
    // Move past receipt before the first access, when the response document is created.
    clock.skip(120_000.0);
    assert_eq!(
        read(
            &mut rt,
            r#"var response = dated.responseXML;
               response.cookie = 'detached=1';
               [response.URL, response.documentURI, dated.responseURL, response.domain,
                response.referrer, response.title, response.readyState, response.location === null,
                response.defaultView === null, response.cookie, document.cookie,
                document.location === location, document.URL].join('|')"#,
        ),
        concat!(
            "https://final.test:8443/result.xml#part|https://final.test:8443/result.xml#part|",
            "https://final.test:8443/result.xml|requester.test|||complete|true|true||active=1|true|",
            "https://requester.test:8443/page"
        ),
    );
    assert_eq!(
        read(
            &mut rt,
            r#"function localTimestamp(value) {
                 var parts = /^(\d\d)\/(\d\d)\/(\d{4}) (\d\d):(\d\d):(\d\d)$/.exec(value);
                 return new Date(+parts[3], parts[1] - 1, +parts[2], +parts[4], +parts[5], +parts[6]).getTime();
               }
               [localTimestamp(response.lastModified), localTimestamp(fallback.responseXML.lastModified),
                localTimestamp(invalid.responseXML.lastModified)].join('|')"#,
        ),
        format!("784111777000|{receipt_time}|{receipt_time}"),
    );
    assert_eq!(
        read(
            &mut rt,
            "[epoch, beforeEpoch, leapDay, wrongWeekday].map(x => localTimestamp(x.responseXML.lastModified)).join('|')",
        ),
        format!("0|-1000|-58015504000|{receipt_time}"),
    );
}
