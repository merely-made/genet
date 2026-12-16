// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! End-to-end document loading and pixels. Use the real queued command
//! protocol: no callbacks install a prepared graph for a test.

use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, NoScriptLoader, Runtime};
use std::sync::{Arc, Mutex};

struct Resources(Arc<Mutex<Vec<String>>>);
impl FetchHandler for Resources {
    fn fetch(&self, req: FetchRequest) -> FetchOutcome {
        self.0.lock().unwrap().push(req.url.clone());
        let img = req.url == "https://cdn.test/dir/pixel.svg";
        let mut kind = "cors";
        let mut status = 200;
        let mut mime = "image/svg+xml; charset=utf-8";
        let mut url = req.url.clone();
        if !img {
            assert_eq!(req.mode, "cors");
            assert_eq!(req.credentials, "same-origin");
            assert!(!url.contains('#'));
        }
        let doc = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <script>globalThis.badFilterScript = true</script>
            <filter id="tint"><feFlood flood-color="lime"/></filter>
            <filter id="move"><feOffset dx="6"/></filter>
            <filter id="bitmap"><feImage href="pixel.svg" preserveAspectRatio="none"/></filter>
            <filter id="part"><feImage href="#shape"/></filter>
            <rect id="shape" x="4" width="5" height="5" fill="blue"/>
        </svg>"##;
        let body = match req.url.as_str() {
            "https://a.test/effects.svg" => {
                kind = "basic";
                doc
            },
            "https://cdn.test/effects.svg" => {
                url = "https://cdn.test/dir/effects.svg".to_owned();
                doc
            },
            "https://cdn.test/dir/pixel.svg" => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="blue"/></svg>"#
            },
            "https://a.test/bad.svg" => "<svg",
            "https://a.test/text.svg" => {
                mime = "text/plain";
                doc
            },
            "https://a.test/missing.svg" => {
                status = 404;
                doc
            },
            "https://cdn.test/opaque.svg" => {
                kind = "opaque";
                doc
            },
            _ => return FetchOutcome::network_error(),
        };
        FetchOutcome {
            network_error: false,
            status,
            status_text: "".into(),
            response_type: kind.into(),
            redirected: req.url != url,
            url,
            headers: vec![("Content-Type".into(), mime.into())],
            body: body.as_bytes().to_vec(),
        }
    }
}

fn pixels<E: ScriptEngine>(rt: &mut Runtime<E>, code: &str, expected: &str) {
    let result = rt.eval(code).unwrap();
    assert_eq!(rt.value_to_string(&result).unwrap(), expected, "{code}");
}

fn resources<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    let seen = Arc::new(Mutex::new(vec![]));
    rt.set_base_url("https://a.test/page").unwrap();
    rt.set_fetch_handler(Box::new(Resources(seen.clone())));
    rt.parse_document_interleaved(r##"<body><svg xmlns="http://www.w3.org/2000/svg">
        <filter id="tint"><feFlood flood-color="blue"/></filter>
        <filter id="part"><feImage href="#shape"/></filter>
        <filter id="movePart" x="-100%" width="300%"><feImage href="#outside"/><feOffset dx="8"/></filter>
        <defs><rect id="outside" x="-6" width="4" height="5" fill="lime"/></defs>
        <filter id="absent"><feImage href="#absent-shape"/></filter>
        <filter id="inward"><feOffset in="SourceAlpha" dx="7" dy="-5" result="shift"/>
          <feFlood flood-color="lime"/><feComposite in2="shift" operator="in"/></filter>
        <filter id="roundtrip" x="-100%" width="300%"><feOffset dx="-20"/><feOffset dx="20"/></filter>
        <defs><g id="shape" transform="translate(3 0)"><rect id="paint" width="5" height="5" fill="lime"/></g></defs>
        <rect width="16" height="8" fill="blue"/>
    </svg></body>"##,&NoScriptLoader);
    pixels(
        &mut rt,
        r#"
        var c=new OffscreenCanvas(16,8), x=c.getContext('2d'), src='url(effects.svg#tint)';
        function at(i,j){return Array.from(x.getImageData(i,j,1,1).data).join()}
        function paint(f){x.clearRect(0,0,16,8);x.fillStyle='red';x.filter=f;x.fillRect(0,0,16,8);return at(4,2)}
        paint('invert(1) '+src);
    "#,
        "255,0,0,255",
    );
    rt.run_event_loop(100).unwrap();
    pixels(&mut rt, "paint(src)", "0,255,0,255");
    pixels(
        &mut rt,
        "paint('url(effects.svg#move)');at(7,2)+':'+at(0,2)",
        "255,0,0,255:0,0,0,0",
    );
    pixels(&mut rt, "paint('url(#tint)')", "0,0,255,255");
    pixels(
        &mut rt,
        "paint('url(#part)')+':'+at(1,2)",
        "0,255,0,255:0,0,0,0",
    );
    pixels(
        &mut rt,
        "document.getElementById('paint').setAttribute('fill','blue');paint('url(#part)')",
        "0,0,255,255",
    );
    pixels(
        &mut rt,
        "paint('url(#movePart)')+':'+at(1,2)",
        "0,255,0,255:0,0,0,0",
    );
    pixels(&mut rt, "paint('url(#absent)')", "0,0,0,0");
    pixels(
        &mut rt,
        "x.clearRect(0,0,16,8);x.filter='url(#inward)';x.fillRect(-6,8,3,3);at(2,4)+':'+at(4,4)",
        "0,255,0,255:0,0,0,0",
    );
    pixels(&mut rt, "paint('url(#roundtrip)')", "255,0,0,255");
    pixels(
        &mut rt,
        "x.filter='none'; x.clearRect(0,0,16,8); x.beginLayer({filter:'url(#inward)'});x.fillRect(-6,8,3,3);x.endLayer();at(2,4)",
        "0,255,0,255",
    );
    pixels(
        &mut rt,
        "paint('url(https://cdn.test/effects.svg#part)')",
        "255,0,0,255",
    );
    rt.run_event_loop(100).unwrap();
    pixels(
        &mut rt,
        "paint('url(https://cdn.test/effects.svg#part)')+':'+at(2,2)",
        "0,0,255,255:0,0,0,0",
    );
    pixels(
        &mut rt,
        "paint('url(https://cdn.test/effects.svg#bitmap)')",
        "0,0,0,0",
    );
    rt.run_event_loop(100).unwrap();
    pixels(
        &mut rt,
        "paint('url(https://cdn.test/effects.svg#bitmap)')",
        "0,0,255,255",
    );
    for url in [
        "bad.svg",
        "missing.svg",
        "text.svg",
        "https://cdn.test/opaque.svg",
        "absent.svg",
    ] {
        let script = format!("paint('invert(1) url({url}#tint)')");
        pixels(&mut rt, &script, "255,0,0,255");
        rt.run_event_loop(100).unwrap();
        pixels(&mut rt, &script, "255,0,0,255");
    }
    pixels(&mut rt, "typeof badFilterScript", "undefined");
    let requests = seen.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|s| s.as_str() == "https://a.test/effects.svg")
            .count(),
        1
    );
    assert_eq!(requests.len(), 8, "{requests:?}");
}
#[test]
fn resources_bole() {
    resources::<script_engine_boa::BoaEngine>();
}
#[test]
#[cfg(target_pointer_width = "64")]
fn resources_vano() {
    resources::<script_engine_nova::NovaEngine>();
}
