// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::read;
use genet_static_dom::StaticDocument;
use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, Runtime};

struct EncodedResponse {
    content_type: &'static str,
    bytes: &'static [u8],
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
            headers: vec![("content-type".to_owned(), self.content_type.to_owned())],
            body: self.bytes.to_vec(),
        }
    }
}

pub(super) fn response_document_after_reopen<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.load_dom(&StaticDocument::parse("<!doctype html><html></html>"));
    rt.set_fetch_handler(Box::new(EncodedResponse {
        content_type: "application/xml",
        bytes: b"<root/>",
    }));
    rt.eval(
        "var x = new XMLHttpRequest(); x.open('GET', 'http://x/first');
         x.responseType = 'document'; x.send();",
    )
    .unwrap();
    rt.run_microtasks();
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
        content_type,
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
