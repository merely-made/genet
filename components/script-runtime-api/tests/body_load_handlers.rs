// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, expression: &str) -> String {
    let value = rt
        .eval(expression)
        .unwrap_or_else(|error| panic!("{}\n{expression}", rt.describe_error(&error)));
    rt.value_to_string(&value).expect("string result")
}

fn parse<E: ScriptEngine>(html: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    let report = rt.parse_document_interleaved(html, &NoScriptLoader);
    assert_eq!(report.script_exceptions, 0);
    rt
}

fn parser_uses_the_actual_window_slot<E: ScriptEngine>() {
    let mut rt = parse::<E>(
        r#"
        <!doctype html>
        <head><script>
          var order = [];
          var title = 'global';
          window.addEventListener('load', () => order.push('before'));
        </script></head>
        <body title="element" onload="order.push(event.type + ':' + (this === window) + ':' + title);">
          <script>
            var parserInstalled = typeof window.onload === 'function' &&
              window.onload === document.body.onload && window.onload.name === 'onload';
            window.addEventListener('load', () => order.push('after'));
          </script>
        </body>
    "#,
    );
    assert_eq!(
        read(&mut rt, "parserInstalled + '|' + order.join(',')"),
        "true|before,load:true:global,after"
    );

    let mut rt = parse::<E>(
        r#"
        <!doctype html><head><script>var framesetLoads = 0;</script></head>
        <frameset onload="framesetLoads++;"></frameset>
    "#,
    );
    assert_eq!(
        read(&mut rt, "document.body.localName + ':' + framesetLoads"),
        "frameset:1"
    );

    let mut rt = parse::<E>(
        r#"
        <!doctype html><head><script>
          var written;
          document.write('<body onload="written = 9">');
          var visible = typeof document.body.onload;
        </script></head>
    "#,
    );
    assert_eq!(read(&mut rt, "visible + ':' + written"), "function:9");
}

fn mutations_share_and_deactivate_the_existing_slot<E: ScriptEngine>() {
    let mut rt = parse::<E>("<!doctype html><body></body>");
    assert_eq!(
        read(
            &mut rt,
            r#"
            var body = document.body;
            var hits = [];
            const fire = () => window.dispatchEvent(new Event('load', { cancelable: true }));
            window.addEventListener('load', () => hits.push('first'));
            body.setAttribute('onload', "hits.push('not used');");
            window.addEventListener('load', () => hits.push('last'));
            window.onload = () => hits.push('IDL');
            const sameSlot = body.onload === window.onload;
            fire();

            body.getAttributeNode('onload').value = "hits.push(event.type); return false;";
            const cancelled = !fire();
            body.removeAttributeNS(null, 'onload');
            const attr = document.createAttribute('onload');
            attr.value = "hits.push('attr node');";
            body.attributes.setNamedItem(attr);
            fire();
            body.removeAttributeNode(attr);

            window.onload = () => hits.push('unaffected');
            body.removeAttribute('onload');
            body.setAttributeNS('urn:test', 'foreign:onload', "hits.push('wrong namespace');");
            fire();
            body.onload = null;
            body.setAttributeNS(null, 'onload', "hits.push('new content');");
            fire();
            sameSlot + ':' + cancelled + '|' + hits.join(',')
        "#
        ),
        "true:true|first,IDL,last,first,load,last,first,last,attr node,first,last,unaffected,first,last,new content",
    );
    assert_eq!(
        read(
            &mut rt,
            r#"
            hits.length = 0;
            document.open();
            document.write('<body onload="hits.push(123)">');
            document.close();
            fire();
            hits.join(',')
        "#
        ),
        "first,last,123",
    );
}

fn only_the_live_document_can_install_authored_code<E: ScriptEngine>() {
    let mut rt = parse::<E>("<!doctype html><body></body>");
    rt.set_base_url("https://body-load.test/page").unwrap();
    assert_eq!(
        read(
            &mut rt,
            r#"
            var log = [];
            var documentless = new DOMParser().parseFromString('<body onload="log.push(1)">', 'text/html');
            documentless.body.setAttribute('onload', 'log.push(2)');
            const inert = documentless.body.onload === null && window.onload === null;
            const child = document.createElement('iframe');
            child.srcdoc = `<body onload="parent.log.push((this === window) + ':' + typeof parent.log)">`;
            document.body.appendChild(child);
            const disabled = document.createElement('iframe');
            disabled.setAttribute('sandbox', 'allow-same-origin');
            disabled.srcdoc = '<body onload="parent.log.push(3)">';
            document.body.appendChild(disabled);
            inert
        "#
        ),
        "true",
    );
    rt.run_event_loop(100).unwrap();
    rt.run_event_loop(100).unwrap();
    assert_eq!(read(&mut rt, "log.join(',')"), "true:object");
    assert_eq!(
        read(
            &mut rt,
            r#"
            const childWindow = child.contentWindow;
            var oldBody = child.contentDocument.body;
            const borrowed = Object.getOwnPropertyDescriptor(Node.prototype, 'onload').get;
            const realChildFunction = borrowed.call(oldBody) instanceof childWindow.Function;
            Element.prototype.setAttribute.call(oldBody, 'onload',
              "parent.log.push('mutated:' + (this === window) + ':' + event.type)");
            childWindow.dispatchEvent(new childWindow.Event('load'));
            const blocked = disabled.contentWindow;
            blocked.document.body.setAttribute('onload', 'parent.log.push(4)');
            blocked.dispatchEvent(new blocked.Event('load'));
            child.remove();
            oldBody.setAttribute('onload', 'log.push(5)');
            window.dispatchEvent(new Event('load'));
            realChildFunction + ':' + (window.onload === null) + '|' + log.join(',')
        "#
        ),
        "true:true|true:object,mutated:true:load",
    );
}

fn body_content_respects_enforced_policy<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_document_response_headers(vec![
        (
            "Content-Security-Policy".to_owned(),
            "default-src 'none'; script-src-attr 'unsafe-inline'".to_owned(),
        ),
        (
            "Content-Security-Policy-Report-Only".to_owned(),
            "script-src-attr 'none'".to_owned(),
        ),
    ]);
    rt.parse_document_interleaved("<body onload='window.ran = true'></body>", &NoScriptLoader);
    assert_eq!(read(&mut rt, "ran"), "true");

    let mut rt = parse::<E>(
        r#"
        <head><meta id="policy" http-equiv="Content-Security-Policy" content="script-src-attr 'none'">
        <script>document.getElementById('policy').remove(); var policyRuns = 0;</script></head>
        <body onload="policyRuns++"></body>
    "#,
    );
    assert_eq!(
        read(
            &mut rt,
            "String(policyRuns) + ':' + (window.onload === null)"
        ),
        "0:true"
    );
    assert_eq!(
        read(
            &mut rt,
            r#"
            window.onload = () => policyRuns += 2;
            document.body.setAttribute('onload', 'policyRuns += 10');
            window.dispatchEvent(new Event('load'));
            policyRuns
        "#
        ),
        "2",
    );

    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_document_response_headers(vec![(
        "Content-Security-Policy".to_owned(),
        "script-src 'unsafe-inline' 'nonce-YQ=='".to_owned(),
    )]);
    rt.parse_document_interleaved(
        "<body nonce='YQ==' onload='window.disallowed = true'></body>",
        &NoScriptLoader,
    );
    assert_eq!(
        read(
            &mut rt,
            "typeof disallowed + ':' + (window.onload === null)"
        ),
        "undefined:true"
    );

    let mut rt = parse::<E>("<head></head><body></body>");
    read(
        &mut rt,
        r#"
        var policy = document.createElement('meta');
        policy.setAttribute('http-equiv', 'Content-Security-Policy');
        policy.content = "script-src-attr 'none'";
        document.head.appendChild(policy);
        policy.remove();
        var inherited = document.createElement('iframe');
        inherited.srcdoc = '<body onload="parent.unexpected = true">';
        document.body.appendChild(inherited);
    "#,
    );
    rt.run_event_loop(100).unwrap();
    assert_eq!(
        read(
            &mut rt,
            "typeof unexpected + ':' + (inherited.contentDocument.body.onload === null)"
        ),
        "undefined:true"
    );
}

macro_rules! for_engines {
    ($test:ident, $bole:ident, $vano:ident) => {
        #[test]
        fn $bole() {
            $test::<script_engine_boa::BoaEngine>();
        }

        #[cfg(not(target_arch = "wasm32"))]
        #[test]
        fn $vano() {
            $test::<script_engine_nova::NovaEngine>();
        }
    };
}

for_engines!(
    parser_uses_the_actual_window_slot,
    parser_load_bole,
    parser_load_vano
);
for_engines!(
    mutations_share_and_deactivate_the_existing_slot,
    mutation_bole,
    mutation_vano
);
for_engines!(
    only_the_live_document_can_install_authored_code,
    owner_bole,
    owner_vano
);
for_engines!(
    body_content_respects_enforced_policy,
    policy_bole,
    policy_vano
);
